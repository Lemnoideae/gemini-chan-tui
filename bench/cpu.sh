#!/usr/bin/env bash
# Measure CPU usage of a command's whole process tree as percent of one core.
#
# Usage:
#   bench/cpu.sh --cmd "<command>" [--warmup 10] [--duration 20] [--tmux 200x60] [--isolate] [--label name]
#   bench/cpu.sh --pid <pid> [--duration 20]          # attach, never kills it
#
# percent = (utime + stime delta in clock ticks) / CLK_TCK / duration * 100, summed over the tree.
# Children that exit during the window are not counted; use mem.sh to spot short-lived children.
set -euo pipefail
source "$(dirname -- "${BASH_SOURCE[0]}")/lib.sh"

cmd="" attach_pid="" warmup=10 duration=20 geometry="" label="" isolate=0
while (($#)); do
  case $1 in
    --cmd) cmd=$2; shift 2 ;;
    --pid) attach_pid=$2; shift 2 ;;
    --warmup) warmup=$2; shift 2 ;;
    --duration) duration=$2; shift 2 ;;
    --tmux) geometry=$2; shift 2 ;;
    --label) label=$2; shift 2 ;;
    --isolate) isolate=1; shift ;;
    -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
    *) bench_die "unknown argument: $1" ;;
  esac
done
[[ -n $cmd || -n $attach_pid ]] || bench_die "--cmd or --pid is required"
[[ -z $cmd || -z $attach_pid ]] || bench_die "use either --cmd or --pid"
[[ $warmup =~ ^[0-9]+$ && $duration =~ ^[0-9]+$ && $duration -gt 0 ]] || bench_die "warmup/duration must be integers"

if [[ -n $attach_pid ]]; then
  [[ -r /proc/$attach_pid/stat ]] || bench_die "no such pid: $attach_pid"
  BENCH_PID=$attach_pid
  warmup=0
else
  trap bench_cleanup EXIT INT TERM
  ((isolate)) && bench_isolate
  bench_launch "$cmd" "$geometry"
fi

clk_tck=$(getconf CLK_TCK)
sleep "$warmup"
declare -A before=()
for pid in $(bench_tree "$BENCH_PID"); do before[$pid]=$(bench_cpu_ticks "$pid"); done
sleep "$duration"
[[ -d /proc/$BENCH_PID ]] || bench_die "target exited during the measurement window"

total=0
printf 'label=%s warmup=%ss duration=%ss clk_tck=%s\n' "${label:-run}" "$warmup" "$duration" "$clk_tck"
for pid in $(bench_tree "$BENCH_PID"); do
  [[ -n ${before[$pid]:-} ]] || continue   # started after the window opened
  delta=$(($(bench_cpu_ticks "$pid") - before[$pid]))
  total=$((total + delta))
  awk -v p="$pid" -v c="$(cat "/proc/$pid/comm" 2>/dev/null)" -v d="$delta" -v hz="$clk_tck" -v s="$duration" \
    'BEGIN { printf "%-8s %-18s %6.2f%%\n", p, c, d / hz / s * 100 }'
done
awk -v d="$total" -v hz="$clk_tck" -v s="$duration" 'BEGIN { printf "TREE_TOTAL                  %6.2f%%\n", d / hz / s * 100 }'
