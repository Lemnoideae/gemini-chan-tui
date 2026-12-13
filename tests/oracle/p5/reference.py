"""Deterministic vectors produced by the legacy headless Python functions."""
import importlib.util
import json
import random
from pathlib import Path

root = Path(__file__).resolve().parents[3]
spec = importlib.util.spec_from_file_location('wayland_overlay', root / 'overlay/wayland_overlay.py')
if spec is None or spec.loader is None:
    raise RuntimeError('Cannot load legacy overlay')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
ns = vars(module)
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
    current = [float(rng.randrange(0, 20)), float(rng.randrange(0, 20))]
    residual = [0.0, 0.0]
    steps = []
    for dx, dy in [(50, 50), (70, 70), (45, 45), (-10, -10)]:
        old, prior = current[:], residual[:]
        def set_margins(x, y, current=current):
            current[:] = [max(0, min(20, x)), max(0, min(20, y))]
            return current
        residual = ns['apply_clamped_drag_delta'](current, residual, dx, dy, anchor, set_margins)
        steps.append({'old': old, 'prior': prior, 'delta': [dx, dy], 'current': current[:], 'residual': residual})
    drags.append({'anchor': anchor, 'steps': steps})
menus = []
for lang in ['ko', 'en', 'ja', 'zh', 'zh-TW']:
    for i in range(10):
        cfg = {'showCharacter':bool(i%2), 'showBubble':bool(i%3), 'ctxRingDisplay':['always','click','hidden'][i%3], 'quotaRingDisplay':['hidden','click','always'][i%3], 'alwaysShow':bool(i%2), 'ctxReadout':['percent','tokens'][i%2], 'size':[160,220,280,360][i%4], 'shadow':['off','soft','medium','strong'][i%4], 'anchor':anchors[i%4], 'layer':['top','overlay'][i%2]}
        snap = {'labels': {'auto':lang+' auto', 'skinDefault':lang+' default', 'hide':lang+' hide', 'show':lang+' show', 'ringDisplay.click':lang+' click'}, 'overlayConfig':cfg, 'config':{'language':lang, 'pinned':'idle' if i%2 else None, 'autoMode':bool(i%2), 'skin':'custom' if i%2 else 'auto'}, 'characterVisible':bool(i%2), 'actions':[{'id':'idle','group':'vibe','label':'idle '+lang},{'id':'work','group':'work','label':'work '+lang}], 'availableSkins':[{'id':'default'}, {'id':'custom','label':'Custom'}, {'id':'error','label':'Error'}], 'quota':{'selection':'pro' if i%2 else None, 'pools':[{'id':'pro','label':'Pro'}]}, 'toy':{'kind':[None,'feather','yarn'][i%3]}}
        menus.append({'input':snap,'menu':ns['build_menu_spec'](snap),'tray':ns['build_tray_menu_spec'](snap)})
print(json.dumps({'geometry':geometry, 'drags':drags, 'menus':menus},ensure_ascii=False,separators=(',',':')))
