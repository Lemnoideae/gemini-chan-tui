"""Fill the overlay's image/shadow surface cache the way on_draw does and report RSS.

Usage: python3 -B bench/probes/overlay_cache_probe.py [size=220] [scale=1.5] [shadow=strong]
Frames come from $GEMINI_CHAN_CACHE_DIR or ~/.cache/gemini-chan-tui/frames (skins excluded),
matching src/paths.mjs. Needs the same Python/GObject/cairo stack as overlay/wayland_overlay.py,
but no Wayland display: only module-level helpers and unbound Overlay methods are used.
"""
import glob
import importlib
import os
import sys
import types

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, 'overlay'))
wo = importlib.import_module('wayland_overlay')


def rss_kib():
    with open('/proc/self/status') as fh:
        for line in fh:
            if line.startswith('VmRSS:'):
                return int(line.split()[1])
    return 0


def surface_bytes(cache):
    total = 0
    for value in cache.values():
        surface = value[0] if isinstance(value, tuple) else value
        total += surface.get_stride() * surface.get_height()
    return total


def main():
    size = int(sys.argv[1]) if len(sys.argv) > 1 else 220
    scale = float(sys.argv[2]) if len(sys.argv) > 2 else 1.5
    shadow = sys.argv[3] if len(sys.argv) > 3 else 'strong'
    frame_dir = os.environ.get('GEMINI_CHAN_CACHE_DIR') or os.path.expanduser('~/.cache/gemini-chan-tui/frames')
    frames = sorted(p for p in glob.glob(os.path.join(frame_dir, '**', '*.png'), recursive=True)
                    if os.sep + '_skins' + os.sep not in p)
    if not frames:
        sys.exit(f'no frames under {frame_dir}')

    obj = types.SimpleNamespace()
    obj.image = wo.Overlay.image.__get__(obj)
    shadow_image = wo.Overlay.shadow_image.__get__(obj)
    get_dimensions = wo.Overlay.get_dimensions.__get__(obj)
    base = rss_kib()
    checkpoints = {10, 50, 100, wo.MAX_CACHE // 2, wo.MAX_CACHE, wo.MAX_CACHE * 2}
    draw = (0, 0)
    for i, path in enumerate(frames[:wo.MAX_CACHE * 2]):
        ow, oh = get_dimensions(path)
        draw = wo.sprite_dimensions(size, ow, oh, max_width=None)
        img = obj.image(path, draw[0], draw[1], scale, scale, ow, oh)
        if shadow != 'off':
            shadow_image(path, draw[0], draw[1], scale, scale, ow, oh, shadow, img)
        if i + 1 in checkpoints:
            print(f'frames={i + 1:4d} cache_entries={len(obj.cache):3d} '
                  f'surface_bytes={surface_bytes(obj.cache) / 1048576:6.1f}MiB '
                  f'rss_delta={(rss_kib() - base) / 1024:6.1f}MiB')
    print(f'baseline_rss_after_import={base / 1024:.1f}MiB draw={draw[0]}x{draw[1]} logical '
          f'scale={scale} shadow={shadow} MAX_CACHE={wo.MAX_CACHE}')


if __name__ == '__main__':
    main()
