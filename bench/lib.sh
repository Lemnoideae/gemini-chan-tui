#!/usr/bin/env bash
# Shared helpers for bench/mem.sh and bench/cpu.sh. Source this file; do not execute it.
# Linux only: reads /proc/<pid>/{smaps_rollup,status,stat}.

BENCH_ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
BENCH_PID=""
BENCH_TMUX_SESSION=""
BENCH_ISOLATED_DIR=""

bench_die() { printf 'bench: %s\n' "$*" >&2; exit 2; }

# bench_isolate: point GEMINI_CHAN_DATA_DIR at a temp copy of the user's config files so a
# measured instance never touches the live runtime dir (overlay.pid, state.json, ...).
bench_isolate() {
  local src=${GEMINI_CHAN_DATA_DIR:-$HOME/.antigravity-gemini-chan} f
  BENCH_ISOLATED_DIR=$(mktemp -d "${TMPDIR:-/tmp}/gemini-chan-bench.XXXXXX")
  for f in tui-config.json overlay-config.json custom-quotes.json; do
    [[ -f $src/$f ]] && cp -- "$src/$f" "$BENCH_ISOLATED_DIR/$f"
  done
  export GEMINI_CHAN_DATA_DIR=$BENCH_ISOLATED_DIR
}

# bench_launch <cmd> <tmux WxH or empty>: start the target and set BENCH_PID.
bench_launch() {
  local cmd=$1 geometry=$2
  if [[ -n $geometry ]]; then
    [[ $geometry =~ ^([0-9]+)x([0-9]+)$ ]] || bench_die "--tmux expects WxH, got '$geometry'"
    command -v tmux >/dev/null || bench_die "tmux not found"
    BENCH_TMUX_SESSION="gemini-chan-bench-$$"
    tmux new-session -d -s "$BENCH_TMUX_SESSION" -x "${BASH_REMATCH[1]}" -y "${BASH_REMATCH[2]}" \
      -e "GEMINI_CHAN_DATA_DIR=${GEMINI_CHAN_DATA_DIR:-}" -c "$BENCH_ROOT" "exec $cmd"
    sleep 0.5
    BENCH_PID=$(tmux display -p -t "$BENCH_TMUX_SESSION" '#{pane_pid}')
  else
    (cd -- "$BENCH_ROOT" && exec setsid bash -c "exec $cmd") >/dev/null 2>&1 &
    BENCH_PID=$!
    sleep 0.5
  fi
  [[ -r /proc/$BENCH_PID/status ]] || bench_die "target exited immediately: $cmd"
}

# bench_tree <pid>: print pid and all live descendants, one per line.
bench_tree() {
  local pid=$1 child
  [[ -d /proc/$pid ]] || return 0
  printf '%s\n' "$pid"
  for child in $(pgrep -P "$pid" 2>/dev/null); do bench_tree "$child"; done
}

# bench_cpu_ticks <pid>: utime+stime (fields 14,15) in clock ticks, 0 if gone.
bench_cpu_ticks() {
  awk '{ sub(/^.*\) /, ""); print $12 + $13 }' "/proc/$1/stat" 2>/dev/null || echo 0
}

bench_cleanup() {
  local pid
  if [[ -n $BENCH_TMUX_SESSION ]]; then
    tmux kill-session -t "$BENCH_TMUX_SESSION" 2>/dev/null
  elif [[ -n $BENCH_PID ]]; then
    for pid in $(bench_tree "$BENCH_PID" | tac); do kill -TERM "$pid" 2>/dev/null; done
    sleep 1
    for pid in $(bench_tree "$BENCH_PID"); do kill -KILL "$pid" 2>/dev/null; done
  fi
  [[ -n $BENCH_ISOLATED_DIR && -d $BENCH_ISOLATED_DIR ]] && rm -rf -- "$BENCH_ISOLATED_DIR"
  return 0
}
