# bench

Memory and CPU measurement harness for the TUI and the Wayland overlay. It records the baseline
for the Rust migration and later serves as the regression gate.

Linux only: all numbers come from `/proc/<pid>/smaps_rollup`, `/proc/<pid>/status`, and `/proc/<pid>/stat`.

## Scripts

| Script | Measures |
| :--- | :--- |
| `mem.sh` | Rss, Pss, Private_Dirty, Swap, and VmHWM of the whole process tree (the target plus all descendants) every `--interval` seconds. Writes CSV and prints a per-process summary with a `TREE_TOTAL` row |
| `cpu.sh` | CPU of the process tree as percent of one core: utime + stime delta in clock ticks / `CLK_TCK` / duration × 100 |
| `probes/halfblock_probe.mjs` | Halfblock renderer cache growth (decoded PNG cache vs frame string cache) |
| `probes/decode_bench.mjs` | Per-frame cost of `decodePng` and `renderHalfblock` against the 24 fps budget |
| `probes/overlay_cache_probe.py` | Overlay `image`/`shadow_image` surface cache size when full, using the real overlay methods without a display |

`--cmd` launches the target, and the script kills it at the end. `--pid` attaches to a running
process read-only and never kills it.

## Reference commands

These are the conditions behind the baseline in the private P0 plan. Results are written to
`bench/results/` (git-ignored).

```sh
# TUI: tmux keeps a real pty; 200x60 terminal, scale 4x, character always visible
bench/mem.sh --label tui-kitty     --tmux 200x60 --duration 60  --cmd "node bin/gemini-chan-tui.mjs --renderer kitty --scale 4x --always-show"
bench/mem.sh --label tui-halfblock --tmux 200x60 --duration 240 --cmd "node bin/gemini-chan-tui.mjs --renderer halfblock --scale 4x --always-show"
bench/cpu.sh --label tui-kitty     --tmux 200x60 --warmup 8   --duration 20 --cmd "node bin/gemini-chan-tui.mjs --renderer kitty --scale 4x --always-show"
bench/cpu.sh --label tui-halfblock --tmux 200x60 --warmup 120 --duration 20 --cmd "node bin/gemini-chan-tui.mjs --renderer halfblock --scale 4x --always-show"

# Overlay: --isolate uses a temp GEMINI_CHAN_DATA_DIR with copied configs, so it never touches
# the live overlay.pid or state files. A second character is visible on screen while it runs.
bench/mem.sh --label overlay --isolate --duration 600 --interval 10 --cmd "node bin/gemini-chan-overlay.mjs"
bench/cpu.sh --label overlay --isolate --warmup 60 --duration 30 --cmd "node bin/gemini-chan-overlay.mjs"

# Probes
node bench/probes/decode_bench.mjs idle
node --expose-gc bench/probes/halfblock_probe.mjs 200 56 4x 640
python3 -B bench/probes/overlay_cache_probe.py 220 1.5 strong
```

## Reading the numbers

- **RSS** counts shared library pages in full. **PSS** splits shared pages across their users and
  is the fairest per-process number. **Private_Dirty** is memory only this process can free.
- `--tmux` TUI runs do not render Kitty graphics, because tmux drops them. The terminal emulator's
  own image memory is therefore **not** included in TUI kitty numbers.
- Short-lived children (for example `agy usage --json` from the quota poller) show up in the
  `mem.sh` CSV but are excluded from `cpu.sh` if they start or exit inside the window.
- Results depend on terminal size, scale, skin, and configuration. Record them with every result.
