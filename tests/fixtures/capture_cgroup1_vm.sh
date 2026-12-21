#!/usr/bin/env bash
# Captures `docker-cgroup1-limited` on a real cgroup v1 host (D-027). GitHub's
# runners are cgroup v2, so this boots Ubuntu 20.04, whose default is still
# the v1 (hybrid) layout, in a KVM virtual machine, installs Docker there, and
# runs capture.sh in a limited container exactly as the cgroup v2 job does.
# The result comes back over a second serial port as a base64 tarball.
#
# With `swap`, it captures `docker-cgroup1-swap-limited` instead: Ubuntu's
# kernel leaves swap accounting off, so the first boot turns it on
# (`swapaccount=1`), adds a swap file, and reboots; the capture runs on the
# second boot with a swap limit, so `memory.memsw.limit_in_bytes` is real.
#
# Usage: capture_cgroup1_vm.sh <out-dir> [swap]   (Linux with KVM, qemu, cloud-localds)
set -euo pipefail

out="$1"
mode="${2:-}"
name=docker-cgroup1-limited
limits="--memory=256m --memory-reservation=200m --cpus=1.5 --cpuset-cpus=0-1"
if [ "$mode" = swap ]; then
  name=docker-cgroup1-swap-limited
  limits="--memory=256m --memory-swap=384m --memory-reservation=200m --cpus=1.5 --cpuset-cpus=0-1"
fi
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
mkdir -p "$out"

curl -fsSL -o "$work/base.img" \
  https://cloud-images.ubuntu.com/focal/current/focal-server-cloudimg-amd64.img
qemu-img create -q -f qcow2 -F qcow2 -b "$work/base.img" "$work/disk.qcow2" 10G

capture_b64="$(base64 -w0 "$here/capture.sh")"
run="stty -F /dev/ttyS1 raw -echo; grep -E 'cgroup' /proc/self/mountinfo > /dev/ttyS1; grep -E '^Swap' /proc/meminfo > /dev/ttyS1; mkdir -p /out && docker run --rm $limits -v /root/fixture:/work:ro -v /out:/out ubuntu:24.04 bash /work/capture.sh $name /out; echo CAPTURE-BEGIN > /dev/ttyS1; tar -C /out -czf - . | base64 -w0 > /dev/ttyS1; echo > /dev/ttyS1; echo CAPTURE-END > /dev/ttyS1; poweroff"
if [ "$mode" = swap ]; then
  # The capture runs from a per-boot script once the kernel has swapaccount=1;
  # on the first boot it does nothing and runcmd turns the accounting on.
  boot_b64="$(printf '#!/bin/bash\ngrep -qw swapaccount=1 /proc/cmdline || exit 0\n%s\n' "$run" | base64 -w0)"
  grub_b64="$(printf 'GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT swapaccount=1"\n' | base64 -w0)"
  cat > "$work/user-data" <<EOF
#cloud-config
package_update: true
packages: [docker.io]
write_files:
  - path: /root/fixture/capture.sh
    encoding: b64
    content: $capture_b64
  - path: /var/lib/cloud/scripts/per-boot/sys-lib-capture.sh
    encoding: b64
    permissions: '0755'
    content: $boot_b64
  - path: /etc/default/grub.d/99-sys-lib-swapaccount.cfg
    encoding: b64
    content: $grub_b64
runcmd:
  - [bash, -c, "fallocate -l 1G /swapfile && chmod 600 /swapfile && mkswap /swapfile && echo '/swapfile none swap sw 0 0' >> /etc/fstab && update-grub && reboot"]
EOF
else
  cat > "$work/user-data" <<EOF
#cloud-config
package_update: true
packages: [docker.io]
write_files:
  - path: /root/fixture/capture.sh
    encoding: b64
    content: $capture_b64
runcmd:
  - [bash, -c, "$run"]
EOF
fi
printf 'instance-id: sys-lib-cgroup1\nlocal-hostname: fixture-host\n' > "$work/meta-data"
cloud-localds "$work/seed.iso" "$work/user-data" "$work/meta-data"

# ttyS0 carries the kernel console; ttyS1 carries only the capture.
timeout 35m qemu-system-x86_64 -enable-kvm -cpu host -m 2048 -smp 4 -display none \
  -drive file="$work/disk.qcow2",if=virtio \
  -drive file="$work/seed.iso",format=raw,if=virtio \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
  -serial file:"$work/console.log" -serial file:"$work/capture.log" || true

echo "--- cgroup mounts in the VM"
sed -n '1,/CAPTURE-BEGIN/p' "$work/capture.log" | grep -v CAPTURE-BEGIN || true
if ! grep -q CAPTURE-END "$work/capture.log"; then
  echo "no capture came back; the console says:" >&2
  tail -n 80 "$work/console.log" >&2
  exit 1
fi
sed -n '/CAPTURE-BEGIN/,/CAPTURE-END/p' "$work/capture.log" | sed '1d;$d' | tr -d '\r\n' \
  | base64 -d | tar -C "$out" -xzf -
cat "$out/$name/CAPTURED.txt"
