#!/usr/bin/env bash
# Sample memory of a command's whole process tree from /proc and print CSV plus a summary.
#
# Usage:
#   bench/mem.sh --cmd "<command>" [--duration 60] [--interval 2] [--tmux 200x60]
#                [--isolate] [--label name] [--out results/file.csv]
#   bench/mem.sh --pid <pid> [--duration 60] [--interval 2] ...   # attach, never kills it
#
# --tmux WxH runs the command in a detached tmux session of that size (needed for the TUI).
# --isolate runs it with a temp GEMINI_CHAN_DATA_DIR (copied configs) so it never touches the
# live runtime dir; use it for the overlay, which is a singleton keyed by overlay.pid.
set -euo pipefail
source "$(dirname -- "${BASH_SOURCE[0]}")/lib.sh"

cmd="" attach_pid="" duration=60 interval=2 geometry="" label="" out="" isolate=0
while (($#)); do
  case $1 in
    --cmd) cmd=$2; shift 2 ;;
    --pid) attach_pid=$2; shift 2 ;;
    --duration) duration=$2; shift 2 ;;
    --interval) interval=$2; shift 2 ;;
    --tmux) geometry=$2; shift 2 ;;
    --label) label=$2; shift 2 ;;
    --out) out=$2; shift 2 ;;
    --isolate) isolate=1; shift ;;
    -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
    *) bench_die "unknown argument: $1" ;;
  esac
done
[[ -n $cmd || -n $attach_pid ]] || bench_die "--cmd or --pid is required"
[[ -z $cmd || -z $attach_pid ]] || bench_die "use either --cmd or --pid"
[[ $duration =~ ^[0-9]+$ && $interval =~ ^[0-9]+$ && $interval -gt 0 ]] || bench_die "duration/interval must be integers"

if [[ -n $attach_pid ]]; then
  [[ -r /proc/$attach_pid/status ]] || bench_die "no such pid: $attach_pid"
  BENCH_PID=$attach_pid
else
  trap bench_cleanup EXIT INT TERM
  ((isolate)) && bench_isolate
  bench_launch "$cmd" "$geometry"
fi

if [[ -z $out ]]; then
  mkdir -p "$BENCH_ROOT/bench/results"
  out="$BENCH_ROOT/bench/results/mem-${label:-run}-$(date +%y%m%d-%H%M%S).csv"
fi
mkdir -p "$(dirname -- "$out")"
printf 't,pid,comm,rss_kb,pss_kb,private_dirty_kb,swap_kb,hwm_kb\n' >"$out"

kb() { awk -v k="$1:" '$1 == k { print $2; found = 1 } END { if (!found) print 0 }' "$2" 2>/dev/null; }

for ((t = 0; t <= duration; t += interval)); do
  [[ -d /proc/$BENCH_PID ]] || { echo "bench: target exited at t=${t}s" >&2; break; }
  for pid in $(bench_tree "$BENCH_PID"); do
    rollup=/proc/$pid/smaps_rollup status=/proc/$pid/status
    [[ -r $rollup ]] || continue
    printf '%s,%s,%s,%s,%s,%s,%s,%s\n' "$t" "$pid" "$(tr ',' '_' 2>/dev/null <"/proc/$pid/comm")" \
      "$(kb Rss "$rollup")" "$(kb Pss "$rollup")" "$(kb Private_Dirty "$rollup")" \
      "$(kb Swap "$rollup")" "$(kb VmHWM "$status")" >>"$out"
  done
  ((t + interval <= duration)) && sleep "$interval"
done

# Summary per comm (pid changes for short-lived children are folded by name) and for the tree total.
awk -F, -v label="${label:-run}" '
  NR == 1 { next }
  { tot_rss[$1] += $4; tot_pss[$1] += $5; tot_pd[$1] += $6
    if ($4 > max_rss[$3]) max_rss[$3] = $4
    if ($5 > max_pss[$3]) max_pss[$3] = $5
    last_t = $1 }
  { if ($1 == last_t) { last_rss[$3] = $4; last_pss[$3] = $5; last_pd[$3] = $6; hwm[$3] = $8 } }
  END {
    printf "label=%s samples_until=%ss\n", label, last_t
    printf "%-18s %10s %10s %10s %10s %10s\n", "process", "last_rss", "last_pss", "last_pdirty", "max_rss", "hwm"
    for (c in max_rss)
      printf "%-18s %8.1fMi %8.1fMi %8.1fMi %8.1fMi %8.1fMi\n", c, last_rss[c]/1024, last_pss[c]/1024, last_pd[c]/1024, max_rss[c]/1024, hwm[c]/1024
    max_tree = 0
    for (s in tot_pss) if (tot_pss[s] > max_tree) max_tree = tot_pss[s]
    printf "%-18s %8.1fMi %8.1fMi %8.1fMi %8.1fMi (max tree PSS)\n", "TREE_TOTAL", tot_rss[last_t]/1024, tot_pss[last_t]/1024, tot_pd[last_t]/1024, max_tree/1024
  }' "$out"
echo "csv: $out"
