"""Deterministic vectors produced by the legacy headless Python functions."""
import importlib.util
import json
import random
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[3]
spec = importlib.util.spec_from_file_location('wayland_overlay', root / 'overlay/wayland_overlay.py')
if spec is None or spec.loader is None:
    raise RuntimeError('Cannot load legacy overlay')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
ns = vars(module)
if '--menus' in sys.argv:
    snapshots = json.load(sys.stdin)
    print(json.dumps([{'menu': ns['build_menu_spec'](snap), 'tray': ns['build_tray_menu_spec'](snap)} for snap in snapshots], ensure_ascii=False, separators=(',', ':')))
    sys.exit(0)
rng = random.Random(0x504155)
anchors = ['bottom-right', 'bottom-left', 'top-right', 'top-left']
geometry = []
for i in range(400):
    anchor = anchors[i % 4]
    monitor = None if i % 5 == 0 else [rng.randrange(150, 2500), rng.randrange(150, 1500)]
    width, height = rng.randrange(284, 600), rng.randrange(230, 600)
    x, y = rng.randrange(-800, 2500) + rng.choice([0, 0.5]), rng.randrange(-800, 1500) + rng.choice([0, 0.5])
    rect = ns['ring_visible_rect']((10, 10, 76, 76), None if i % 2 else (15, 90, 232, 190))
    char = ns['clamp_overlay_margins'](x, y, anchor, width, height, monitor)
    ring = ns['clamp_ring_margins'](x, y, anchor, 252, 290, rect, monitor)
    edge = ns['right_edge_metrics'](int(x), anchor, width, monitor)
    default = ns['default_ring_margins']('quota' if i % 2 else 'ctx', anchor, x, y, width, height)
    geometry.append({'x':x, 'y':y, 'anchor':anchor, 'monitor':monitor, 'width':width, 'height':height, 'edge_x':int(x), 'rect':rect, 'char':char, 'ring':ring, 'edge':edge, 'default':default, 'kind':'quota' if i % 2 else 'ctx'})
drags = []
for i in range(400):
    anchor = anchors[i % 4]
    low_x, low_y = rng.randrange(-60, 0), rng.randrange(-60, 0)
    high_x, high_y = rng.randrange(1, 100), rng.randrange(1, 100)
    current = [float(rng.randrange(low_x, high_x + 1)), float(rng.randrange(low_y, high_y + 1))]
    residual = [0.0, 0.0]
    steps = []
    for _ in range(rng.randrange(3, 9)):
        dx = rng.randrange(-120, 121) + rng.choice([0, 0.5])
        dy = rng.randrange(-120, 121) + rng.choice([0, 0.5])
        old, prior = current[:], residual[:]
        def set_margins(x, y, current=current, low_x=low_x, low_y=low_y, high_x=high_x, high_y=high_y):
            current[:] = [max(low_x, min(high_x, x)), max(low_y, min(high_y, y))]
            return current
        residual = ns['apply_clamped_drag_delta'](current, residual, dx, dy, anchor, set_margins)
        steps.append({'old': old, 'prior': prior, 'delta': [dx, dy], 'current': current[:], 'residual': residual})
    drags.append({'anchor': anchor, 'bounds': [low_x, low_y, high_x, high_y], 'steps': steps})
print(json.dumps({'geometry':geometry, 'drags':drags},ensure_ascii=False,separators=(',',':')))
