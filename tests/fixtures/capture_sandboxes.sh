#!/usr/bin/env bash
# Captures the two sandboxes whose `/proc` and `/sys` are not a plain Linux
# host's or container's (E-98), and runs sys-lib itself inside each:
#
#   gvisor             an Ubuntu 24.04 container under gVisor's `runsc`, whose
#                      kernel is a program, with Docker's limits on it
#   vm-firecracker     a Firecracker microVM booted from the same image, with
#                      no init system: only /proc, /sys, and /run are mounted
#
# Usage: capture_sandboxes.sh <out-dir> <summary-binary>
# (x86-64 Linux with Docker, KVM, and sudo; the binary is a static build of
# examples/summary.rs. Meant for a throwaway machine: it installs runsc.)
set -euo pipefail

readonly FIRECRACKER=v1.19.0

out="$(realpath -m "$1")"
summary="$(realpath "$2")"
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
mkdir -p "$out"

echo "::group::gVisor"
url=https://storage.googleapis.com/gvisor/releases/release/latest/x86_64
(
  cd "$work"
  curl -fsSLO "$url/gvisor.tar.zstd"
  curl -fsSLO "$url/gvisor.tar.zstd.sha512"
  sha512sum -c gvisor.tar.zstd.sha512
  sudo tar --zstd -xf gvisor.tar.zstd -C /usr/local/bin
)
sudo /usr/local/bin/runsc install
sudo systemctl restart docker
runsc --version
gvisor() {
  docker run --rm --runtime=runsc --memory=256m --cpus=1.5 \
    -v "$here:/work:ro" -v "$out:/out" -v "$summary:/summary:ro" ubuntu:24.04 "$@"
}
gvisor bash /work/capture.sh gvisor /out
gvisor /summary | tee "$work/gvisor.txt"
echo "::endgroup::"

echo "::group::Firecracker"
(
  cd "$work"
  file="firecracker-$FIRECRACKER-x86_64.tgz"
  base="https://github.com/firecracker-microvm/firecracker/releases/download/$FIRECRACKER"
  curl -fsSLO "$base/$file"
  curl -fsSLO "$base/$file.sha256.txt"
  sha256sum -c "$file.sha256.txt"
  tar -xzf "$file"
  mv "release-$FIRECRACKER-x86_64/firecracker-$FIRECRACKER-x86_64" firecracker
)
# The newest guest kernel Firecracker's own CI boots.
s3=https://s3.amazonaws.com/spec.ccfc.min
prefix="$(curl -fsSL "$s3?list-type=2&prefix=firecracker-ci/&delimiter=/" \
  | grep -oP '(?<=<Prefix>)firecracker-ci/[0-9]{8}-[^/]+/(?=</Prefix>)' | sort | tail -1)"
kernel="$(curl -fsSL "$s3?list-type=2&prefix=${prefix}x86_64/vmlinux-" \
  | grep -oP '(?<=<Key>)[^<]*/vmlinux-[0-9]+\.[0-9]+\.[0-9]{1,3}(?=</Key>)' | sort -V | tail -1)"
echo "guest kernel: $kernel"
curl -fsSL -o "$work/vmlinux" "$s3/$kernel"

mkdir "$work/root"
id="$(docker create ubuntu:24.04)"
docker export "$id" | sudo tar -C "$work/root" -xf -
docker rm "$id" > /dev/null
# Docker's marker belongs to the container the export came from, not to a VM.
sudo rm -f "$work/root/.dockerenv"
sudo mkdir -p "$work/root/work" "$work/root/out"
sudo cp "$here/capture.sh" "$work/root/work/"
sudo cp "$summary" "$work/root/summary"
sudo tee "$work/root/init-capture" > /dev/null <<'INIT'
#!/bin/bash
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
mount -t proc proc /proc
mount -t sysfs sys /sys
mount -t tmpfs run /run
hostname fixture-host
bash /work/capture.sh vm-firecracker /out > /out/capture.log 2>&1
/summary > /out/summary.txt 2>&1
sync
mount -o remount,ro /
# The kernel panics when init exits, and `panic=1 reboot=k` ends the VM.
INIT
sudo chmod 755 "$work/root/init-capture"
truncate -s 1G "$work/rootfs.ext4"
sudo mkfs.ext4 -q -d "$work/root" -F "$work/rootfs.ext4"
sudo chown "$(id -u)" "$work/rootfs.ext4"
cat > "$work/vm.json" <<EOF2
{
  "boot-source": {
    "kernel_image_path": "$work/vmlinux",
    "boot_args": "console=ttyS0 reboot=k panic=1 init=/init-capture"
  },
  "drives": [
    {"drive_id": "rootfs", "path_on_host": "$work/rootfs.ext4", "is_root_device": true, "is_read_only": false}
  ],
  "machine-config": {"vcpu_count": 2, "mem_size_mib": 512}
}
EOF2
timeout 5m "$work/firecracker" --no-api --config-file "$work/vm.json" > "$work/console.log" 2>&1 || true
mkdir "$work/mnt"
sudo mount -o loop,ro "$work/rootfs.ext4" "$work/mnt"
if [ ! -f "$work/mnt/out/vm-firecracker/CAPTURED.txt" ]; then
  echo "no capture came back; the log and the console say:" >&2
  cat "$work/mnt/out/capture.log" >&2 || true
  tail -n 80 "$work/console.log" >&2
  exit 1
fi
sudo cp -r "$work/mnt/out/vm-firecracker" "$out/"
cat "$work/mnt/out/summary.txt" | tee "$work/firecracker.txt"
sudo umount "$work/mnt"
echo "::endgroup::"

sudo chown -R "$(id -u):$(id -g)" "$out"
for name in gvisor vm-firecracker; do echo "== $name"; cat "$out/$name/CAPTURED.txt"; done
