// Temporary: the cost of single macOS calls, cold (first call in a fresh
// process) and warm (a loop), to choose between sources with equal values.
#include <mach/mach.h>
#include <mach/mach_time.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/sysctl.h>
#include <unistd.h>

static void op(int which) {
    int v = 0; size_t len = sizeof v;
    struct xsw_usage xs; size_t xl = sizeof xs;
    switch (which) {
    case 0: sysctlbyname("hw.logicalcpu_max", &v, &len, NULL, 0); break;
    case 1: { int mib[2] = {CTL_HW, HW_NCPU}; sysctl(mib, 2, &v, &len, NULL, 0); break; }
    case 2: { host_basic_info_data_t b; mach_msg_type_number_t n = HOST_BASIC_INFO_COUNT;
              host_info(mach_host_self(), HOST_BASIC_INFO, (host_info_t)&b, &n); v = b.logical_cpu_max; break; }
    case 3: sysctlbyname("hw.physicalcpu_max", &v, &len, NULL, 0); break;
    case 4: sysctlbyname("hw.packages", &v, &len, NULL, 0); break;
    case 5: sysctlbyname("vm.swapusage", &xs, &xl, NULL, 0); break;
    case 6: { int mib[2] = {CTL_VM, VM_SWAPUSAGE}; sysctl(mib, 2, &xs, &xl, NULL, 0); break; }
    case 7: { vm_statistics64_data_t s; mach_msg_type_number_t n = HOST_VM_INFO64_COUNT;
              host_statistics64(mach_host_self(), HOST_VM_INFO64, (host_info64_t)&s, &n); break; }
    case 8: { uuid_t u; struct timespec t = {0, 1000000}; gethostuuid(u, &t); break; }
    case 9: { int mib[2]; size_t m = 2; sysctlnametomib("hw.logicalcpu_max", mib, &m); break; }
    case 10: { static int mib[2]; static size_t m = 0; if (!m) { m = 2; sysctlnametomib("hw.logicalcpu_max", mib, &m); }
               sysctl(mib, 2, &v, &len, NULL, 0); break; }
    }
}

static const char *names[] = {"sysctlbyname hw.logicalcpu_max", "sysctl HW_NCPU", "host_info BASIC",
    "sysctlbyname hw.physicalcpu_max", "sysctlbyname hw.packages", "sysctlbyname vm.swapusage",
    "sysctl CTL_VM VM_SWAPUSAGE", "host_statistics64 VM_INFO64", "gethostuuid", "sysctlnametomib",
    "sysctl cached mib logicalcpu_max"};

static int cmp(const void *a, const void *b) { double x = *(double *)a, y = *(double *)b; return x < y ? -1 : x > y; }

int main(int argc, char **argv) {
    mach_timebase_info_data_t tb; mach_timebase_info(&tb);
    if (argc == 3) {
        int w = atoi(argv[2]);
        uint64_t a = mach_absolute_time(); op(w); uint64_t b = mach_absolute_time();
        printf("%f\n", (double)(b - a) * tb.numer / tb.denom); return 0;
    }
    int ops = sizeof names / sizeof *names;
    for (int w = 0; w < ops; w++) {
        double s[100];
        for (int i = 0; i < 100; i++) {
            char cmd[512]; snprintf(cmd, sizeof cmd, "%s one %d", argv[0], w);
            FILE *p = popen(cmd, "r"); fscanf(p, "%lf", &s[i]); pclose(p);
        }
        qsort(s, 100, sizeof *s, cmp);
        for (int i = 0; i < 1000; i++) op(w);
        uint64_t a = mach_absolute_time();
        for (int i = 0; i < 100000; i++) op(w);
        uint64_t b = mach_absolute_time();
        printf("%-36s cold median %8.0f ns   warm %7.0f ns\n", names[w], s[50], (double)(b - a) * tb.numer / tb.denom / 100000);
    }
}
