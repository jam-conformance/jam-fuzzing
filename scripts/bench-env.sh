#!/usr/bin/env bash
# Write the environment of the benchmark machine to a markdown file: the CPU and its frequency
# settings, the kernel, the memory, Docker and the digests of the target images. Run it on the
# benchmark machine after `just bench`, before you download a target again. The script only
# reads, and it needs no root access.
#
# Usage:
#   scripts/bench-env.sh [output]
#
# The default output is bench-env.md in the current directory.

set -u

if [ $# -gt 1 ]; then
    echo "Usage: $0 [output]" >&2
    exit 2
fi

out=${1:-bench-env.md}

section() {
    printf '\n## %s\n\n' "$1"
}

# A failed command does not stop the script: the file records its error.
run() {
    local output
    output=$(bash -c "$1" 2>&1)
    printf '```\n$ %s\n%s\n```\n\n' "$1" "$output"
}

{
    echo "# Benchmark environment"

    section "Summary"
    echo "- CPU: $(sed -n 's/^model name\s*: //p' /proc/cpuinfo | head -1)"
    echo "- Memory: $(awk '/^MemTotal:/ {printf "%.1f GiB", $2 / 1048576}' /proc/meminfo)"
    echo "- OS: $(. /etc/os-release && echo "$PRETTY_NAME")"

    section "Date and system"
    run 'date -u'
    run 'uptime'
    run 'uname -a'
    run 'grep -E "^(PRETTY_NAME|VERSION_ID)=" /etc/os-release'

    section "CPU"
    run 'lscpu'
    run 'lscpu -e=CPU,CORE,SOCKET,NODE,ONLINE,MAXMHZ,MINMHZ'
    run 'grep -H . /sys/devices/system/cpu/smt/active'

    section "Kernel parameters and isolated CPUs"
    run 'cat /proc/cmdline'
    run 'grep -H . /sys/devices/system/cpu/isolated /sys/devices/system/cpu/nohz_full'

    section "Frequency and idle states"
    run 'grep -H . /sys/devices/system/cpu/cpufreq/boost /sys/devices/system/cpu/amd_pstate/status'
    run 'cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_driver | sort | uniq -c'
    run 'cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor | sort | uniq -c'
    run 'cat /sys/devices/system/cpu/cpu*/cpufreq/energy_performance_preference | sort | uniq -c'
    run 'cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_min_freq | sort | uniq -c'
    run 'cat /sys/devices/system/cpu/cpu*/cpufreq/scaling_max_freq | sort | uniq -c'
    run 'cat /sys/devices/system/cpu/cpu*/cpufreq/cpuinfo_max_freq | sort | uniq -c'
    run 'grep -H . /sys/devices/system/cpu/cpuidle/current_driver /sys/devices/system/cpu/cpuidle/current_governor*'
    run 'command -v cpupower >/dev/null && cpupower frequency-info || echo "cpupower is not installed"'

    section "CPU vulnerability mitigations"
    run 'grep -H . /sys/devices/system/cpu/vulnerabilities/*'

    section "Memory and storage"
    run 'free -h'
    run 'swapon --show'
    run 'lsblk -d -o NAME,MODEL,ROTA,SIZE,TRAN'
    run 'cat /proc/mdstat'
    run 'findmnt /tmp || echo "/tmp is on the root file system"'
    run 'df -hT "$(docker info --format "{{.DockerRootDir}}" 2>/dev/null || echo /)"'

    section "Docker and target images"
    run 'docker version --format "client {{.Client.Version}}, server {{.Server.Version}}"'
    run 'docker info --format "storage driver {{.Driver}}, cgroup driver {{.CgroupDriver}}, cgroup v{{.CgroupVersion}}, CPUs {{.NCPU}}, memory {{.MemTotal}}, root dir {{.DockerRootDir}}, security {{.SecurityOptions}}"'
    run 'docker images --digests --format "{{.Repository}}:{{.Tag}}  {{.Digest}}  {{.ID}}  {{.CreatedAt}}"'

    section "Load now"
    run 'ps -eo pcpu,pmem,comm --sort=-pcpu | head -15'
    run 'docker ps --format "{{.Names}}  {{.Image}}  {{.Status}}"'

    section "Run conditions (fill in by hand)"
    echo "- Date of the run:"
    echo "- CPUs of jam-replay (taskset -c):"
    echo "- CPUs of the target (JAM_FUZZ_DOCKER_CPU_SET):"
    echo "- Other tuning (boost, fixed frequency, --docker-elevate-priority):"
    echo "- Other work on the machine during the run:"
} > "$out"

echo "Wrote $out. Fill in its last section by hand." >&2
