# Benchmark environment

## Summary

- CPU: AMD Ryzen 5 PRO 3600 6-Core Processor
- Memory: 15.5 GiB
- OS: Debian GNU/Linux 13 (trixie)

## Date and system

```
$ date -u
Fri Dec 18 15:46:18 UTC 2026
```

```
$ uptime
 15:46:18 up  2:23,  1 user,  load average: 1.33, 1.75, 2.24
```

```
$ uname -a
Linux jam-bench 6.12.117+deb13-amd64 #1 SMP PREEMPT_DYNAMIC Debian 6.12.117-1 (2026-11-12) x86_64 GNU/Linux
```

```
$ grep -E "^(PRETTY_NAME|VERSION_ID)=" /etc/os-release
PRETTY_NAME="Debian GNU/Linux 13 (trixie)"
VERSION_ID="13"
```


## CPU

```
$ lscpu
Architecture:                            x86_64
CPU op-mode(s):                          32-bit, 64-bit
Address sizes:                           43 bits physical, 48 bits virtual
Byte Order:                              Little Endian
CPU(s):                                  12
On-line CPU(s) list:                     0-11
Vendor ID:                               AuthenticAMD
Model name:                              AMD Ryzen 5 PRO 3600 6-Core Processor
CPU family:                              23
Model:                                   113
Thread(s) per core:                      2
Core(s) per socket:                      6
Socket(s):                               1
Stepping:                                0
Frequency boost:                         enabled
CPU(s) scaling MHz:                      62%
CPU max MHz:                             4208.0000
CPU min MHz:                             550.0000
BogoMIPS:                                7186.52
Flags:                                   fpu vme de pse tsc msr pae mce cx8 apic sep mtrr pge mca cmov pat pse36 clflush mmx fxsr sse sse2 ht syscall nx mmxext fxsr_opt pdpe1gb rdtscp lm constant_tsc rep_good nopl xtopology nonstop_tsc cpuid extd_apicid aperfmperf rapl pni pclmulqdq monitor ssse3 fma cx16 sse4_1 sse4_2 x2apic movbe popcnt aes xsave avx f16c rdrand lahf_lm cmp_legacy svm extapic cr8_legacy abm sse4a misalignsse 3dnowprefetch osvw ibs skinit wdt tce topoext perfctr_core perfctr_nb bpext perfctr_llc mwaitx cpb cat_l3 cdp_l3 hw_pstate ssbd mba ibpb stibp vmmcall fsgsbase bmi1 avx2 smep bmi2 cqm rdt_a rdseed adx smap clflushopt clwb sha_ni xsaveopt xsavec xgetbv1 cqm_llc cqm_occup_llc cqm_mbm_total cqm_mbm_local clzero irperf xsaveerptr rdpru wbnoinvd arat npt lbrv svm_lock nrip_save tsc_scale vmcb_clean flushbyasid decodeassists pausefilter pfthreshold avic v_vmsave_vmload vgif v_spec_ctrl umip rdpid overflow_recov succor smca sev sev_es
Virtualization:                          AMD-V
L1d cache:                               192 KiB (6 instances)
L1i cache:                               192 KiB (6 instances)
L2 cache:                                3 MiB (6 instances)
L3 cache:                                32 MiB (2 instances)
NUMA node(s):                            1
NUMA node0 CPU(s):                       0-11
Vulnerability Gather data sampling:      Not affected
Vulnerability Indirect target selection: Not affected
Vulnerability Itlb multihit:             Not affected
Vulnerability L1tf:                      Not affected
Vulnerability Mds:                       Not affected
Vulnerability Meltdown:                  Not affected
Vulnerability Mmio stale data:           Not affected
Vulnerability Reg file data sampling:    Not affected
Vulnerability Retbleed:                  Mitigation; untrained return thunk; SMT enabled with STIBP protection
Vulnerability Spec rstack overflow:      Mitigation; Safe RET
Vulnerability Spec store bypass:         Mitigation; Speculative Store Bypass disabled via prctl
Vulnerability Spectre v1:                Mitigation; usercopy/swapgs barriers and __user pointer sanitization
Vulnerability Spectre v2:                Mitigation; Retpolines; IBPB conditional; STIBP always-on; RSB filling; PBRSB-eIBRS Not affected; BHI Not affected
Vulnerability Srbds:                     Not affected
Vulnerability Tsa:                       Not affected
Vulnerability Tsx async abort:           Not affected
Vulnerability Vmscape:                   Mitigation; IBPB before exit to userspace
```

```
$ lscpu -e=CPU,CORE,SOCKET,NODE,ONLINE,MAXMHZ,MINMHZ
CPU CORE SOCKET NODE ONLINE    MAXMHZ   MINMHZ
  0    0      0    0    yes 4208.0000 550.0000
  1    1      0    0    yes 4208.0000 550.0000
  2    2      0    0    yes 4208.0000 550.0000
  3    3      0    0    yes 4208.0000 550.0000
  4    4      0    0    yes 4208.0000 550.0000
  5    5      0    0    yes 4208.0000 550.0000
  6    0      0    0    yes 4208.0000 550.0000
  7    1      0    0    yes 4208.0000 550.0000
  8    2      0    0    yes 4208.0000 550.0000
  9    3      0    0    yes 4208.0000 550.0000
 10    4      0    0    yes 4208.0000 550.0000
 11    5      0    0    yes 4208.0000 550.0000
```

```
$ grep -H . /sys/devices/system/cpu/smt/active
/sys/devices/system/cpu/smt/active:1
```


## Kernel parameters and isolated CPUs

```
$ cat /proc/cmdline
BOOT_IMAGE=/vmlinuz-6.12.117+deb13-amd64 root=UUID=24ca35f8-92fa-4afe-8a06-45228026d05b ro console=tty0 console=ttyS0,115200 earlyprintk=ttyS0,115200 consoleblank=0 scaleway
```

```
$ grep -H . /sys/devices/system/cpu/isolated /sys/devices/system/cpu/nohz_full
/sys/devices/system/cpu/nohz_full:      (null)
```


## Frequency and idle states

```
$ grep -H . /sys/devices/system/cpu/cpufreq/boost /sys/devices/system/cpu/amd_pstate/status
/sys/devices/system/cpu/cpufreq/boost:1
/sys/devices/system/cpu/amd_pstate/status:active
```

```
$ cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_driver | sort | uniq -c
     12 amd-pstate-epp
```

```
$ cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor | sort | uniq -c
     12 powersave
```

```
$ cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_min_freq | sort | uniq -c
     12 550000
```

```
$ cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_max_freq | sort | uniq -c
     12 4208000
```

```
$ cat /sys/devices/system/cpu/cpu*/cpufreq/cpuinfo_max_freq | sort | uniq -c
     12 4208000
```

```
$ grep -H . /sys/devices/system/cpu/cpuidle/current_driver /sys/devices/system/cpu/cpuidle/current_governor*
/sys/devices/system/cpu/cpuidle/current_driver:acpi_idle
/sys/devices/system/cpu/cpuidle/current_governor:menu
/sys/devices/system/cpu/cpuidle/current_governor_ro:menu
```

```
$ command -v cpupower >/dev/null && cpupower frequency-info || echo "cpupower is not installed"
cpupower is not installed
```


## CPU vulnerability mitigations

```
$ grep -H . /sys/devices/system/cpu/vulnerabilities/*
/sys/devices/system/cpu/vulnerabilities/gather_data_sampling:Not affected
/sys/devices/system/cpu/vulnerabilities/indirect_target_selection:Not affected
/sys/devices/system/cpu/vulnerabilities/itlb_multihit:Not affected
/sys/devices/system/cpu/vulnerabilities/l1tf:Not affected
/sys/devices/system/cpu/vulnerabilities/mds:Not affected
/sys/devices/system/cpu/vulnerabilities/meltdown:Not affected
/sys/devices/system/cpu/vulnerabilities/mmio_stale_data:Not affected
/sys/devices/system/cpu/vulnerabilities/reg_file_data_sampling:Not affected
/sys/devices/system/cpu/vulnerabilities/retbleed:Mitigation: untrained return thunk; SMT enabled with STIBP protection
/sys/devices/system/cpu/vulnerabilities/spec_rstack_overflow:Mitigation: Safe RET
/sys/devices/system/cpu/vulnerabilities/spec_store_bypass:Mitigation: Speculative Store Bypass disabled via prctl
/sys/devices/system/cpu/vulnerabilities/spectre_v1:Mitigation: usercopy/swapgs barriers and __user pointer sanitization
/sys/devices/system/cpu/vulnerabilities/spectre_v2:Mitigation: Retpolines; IBPB: conditional; STIBP: always-on; RSB filling; PBRSB-eIBRS: Not affected; BHI: Not affected
/sys/devices/system/cpu/vulnerabilities/srbds:Not affected
/sys/devices/system/cpu/vulnerabilities/tsa:Not affected
/sys/devices/system/cpu/vulnerabilities/tsx_async_abort:Not affected
/sys/devices/system/cpu/vulnerabilities/vmscape:Mitigation: IBPB before exit to userspace
```


## Memory and storage

```
$ free -h
               total        used        free      shared  buff/cache   available
Mem:            15Gi       798Mi        11Gi       3.9Mi       3.8Gi        14Gi
Swap:          8.0Gi       1.0Mi       8.0Gi
```

```
$ swapon --show
NAME      TYPE      SIZE USED PRIO
/dev/sdb2 partition   4G   1M   -2
/dev/sda2 partition   4G   0B   -3
```

```
$ lsblk -d -o NAME,MODEL,ROTA,SIZE,TRAN
NAME MODEL           ROTA   SIZE TRAN
sda  TOSHIBA HDWD110    1 931.5G sata
sdb  TOSHIBA HDWD110    1 931.5G sata
sr0  Virtual CDROM0     0  1024M usb
```

```
$ df -hT "$(docker info --format "{{.DockerRootDir}}" 2>/dev/null || echo /)"
Filesystem     Type  Size  Used Avail Use% Mounted on
/dev/md1       ext4  911G   14G  852G   2% /
```


## Docker and target images

```
$ docker version --format "client {{.Client.Version}}, server {{.Server.Version}}"
client 29.10.2, server 29.10.2
```

```
$ docker info --format "storage driver {{.Driver}}, cgroup driver {{.CgroupDriver}}, cgroup v{{.CgroupVersion}}, CPUs {{.NCPU}}, memory {{.MemTotal}}, root dir {{.DockerRootDir}}, security {{.SecurityOptions}}"
storage driver overlayfs, cgroup driver systemd, cgroup v2, CPUs 12, memory 16676188160, root dir /var/lib/docker, security [name=apparmor,profile=default name=seccomp,profile=builtin name=cgroupns]
```

```
$ docker images --digests --format "{{.Repository}}:{{.Tag}}  {{.Digest}}  {{.ID}}  {{.CreatedAt}}"
ghcr.io/methodfive/javajam:latest-amd64  sha256:ff56224dea4dd72f8ec70e670480a92cb66d041e2c2398afc9829f100e66a375  ff56224dea4d  2026-12-16 18:36:36 +0000 UTC
ghcr.io/dakk/jampy-target:0.8.1  sha256:0945024419a1e9ae9c4921b7c5aee9b332b4706e2666c3a8d82da2d8bcfbd647  0945024419a1  2026-12-16 12:37:22 +0000 UTC
ghcr.io/philoniare/jam-forge:latest  sha256:08156a60089bb4e96a9fdd6fd1a508dee797a5d74b3b76c0832316ab09c32388  08156a60089b  2026-12-16 06:28:31 +0000 UTC
ghcr.io/bloppan/vinwolf-target:latest  sha256:8bd1ac7a8b336d6c8ce9b3c19404989841e1780a1531924f5ce4cf7416f81ec9  8bd1ac7a8b33  2026-12-15 21:28:32 +0000 UTC
jamdottech/pyjamaz:latest  sha256:20182d6f8c714eb7806e707c9d426a70d1727c4b22b65d1025cff26dac08da9b  20182d6f8c71  2026-12-14 13:22:01 +0000 UTC
ghcr.io/jam-duna/duna-target:latest  sha256:d9c9a62e0adeb56605a6be8be4362c0966ae7421ea25122baa32d2352c45d0a2  d9c9a62e0ade  2026-12-14 05:59:28 +0000 UTC
shimonchick/pbnjam-fuzzer-target:latest  sha256:bf7b42fca558bc33fb8481784eb5c469d9d4d329d7cf63a47bb749a00e74e9fe  bf7b42fca558  2026-12-13 07:33:39 +0000 UTC
ghcr.io/jamixir/jamixir:0.8.1  sha256:f5c60883d11aa47ba65d48b969119f1e70c238c4a3c70614a5c837b6e909f589  f5c60883d11a  2026-12-10 20:53:22 +0000 UTC
ghcr.io/ascrivener/jam-lean:latest  sha256:2ea334c294ccbb2e1d3b56c13c97cb3d6d6f249c51642622de3f28634d1f9e0d  2ea334c294cc  2026-12-09 16:11:47 +0000 UTC
ghcr.io/ascrivener/jam-rs-verified:latest  sha256:183aa64e50b2a09068c835f7ece05f4306913c1625b3e11c8313b397d3601ad4  183aa64e50b2  2026-12-09 15:33:38 +0000 UTC
ghcr.io/fastroll-jam/fastroll:latest  sha256:87814f6a9a18acaf2e6141e16daa07370575d0d10a8278618daa32ec546fd40a  87814f6a9a18  2026-12-09 06:44:30 +0000 UTC
```


## Load now

```
$ ps -eo pcpu,pmem,comm --sort=-pcpu | head -15
%CPU %MEM COMMAND
 2.0  0.0 md1_resync
 0.7  0.4 containerd
 0.7  0.0 md1_raid1
 0.5  0.6 dockerd
 0.1  0.0 kworker/2:1H-kblockd
 0.1  0.0 kworker/0:1H-kblockd
 0.0  0.0 systemd
 0.0  0.0 kworker/8:1H-kblockd
 0.0  0.0 kworker/1:1H-kblockd
 0.0  0.0 sshd-session
 0.0  0.0 kworker/6:1H-kblockd
 0.0  0.0 systemd-resolve
 0.0  0.0 systemd-network
 0.0  0.0 kworker/2:1-events
```

```
$ docker ps --format "{{.Names}}  {{.Image}}  {{.Status}}"

```
