#!/usr/bin/python3
"""Compare the real Cairo/Pango overlay drawing with the native offscreen renderers.

Run from any directory with --output pointing to a writable artifact directory. The
Rust example is built offline; CARGO_HOME must be configured by the caller.
Metrics are per-channel means over the whole image in premultiplied 8-bit space.
"""
import argparse
import importlib.util
import json
import subprocess
import sys
from pathlib import Path

import cairo

# The legacy overlay is a frozen input; importing it must not create __pycache__ there.
sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[3]
KOREAN = '안녕하세요. 오늘 하루도 즐겁게 보내세요. 함께 코드를 작성하고 문제를 해결해 봅시다. 이 문장은 세 줄을 넘어가므로 말줄임표로 끝나야 합니다.'


def legacy_module():
    spec = importlib.util.spec_from_file_location('wayland_overlay', ROOT / 'overlay/wayland_overlay.py')
    if spec is None or spec.loader is None:
        raise RuntimeError('cannot load legacy overlay')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def snapshot():
    return {'overlayConfig': {'size': 220, 'anchor': 'bottom-right', 'shadow': 'medium', 'ctxReadout': 'percent', 'showCharacter': True, 'showBubble': True},
            'bubble': {'text': 'Hello there!', 'style': 'love'}, 'toy': {'kind': 'yarn'},
            'context': {'available': True, 'percent': 37, 'usedText': '37k', 'limitText': '100k', 'cacheHitPct': 28},
            'quota': {'selected': {'id': 'pro', 'percent': 37}, 'lowQuota': False, 'pools': [{'id': 'pro', 'percent': 37, 'countdown': '1h'}]},
            'modelName': 'Gemini Pro', 'labels': {'ctxCardTitle': 'Context', 'quotaCardTitle': 'Quota', 'cacheHit': 'Cache', 'noData': 'No data'}}


def render_shadows(module, output, frame):
    original = cairo.ImageSurface.create_from_png(str(frame))
    sprite = cairo.ImageSurface(cairo.FORMAT_ARGB32, 220, 220)
    cr = cairo.Context(sprite)
    cr.scale(220 / original.get_width(), 220 / original.get_height())
    cr.set_source_surface(original)
    cr.get_source().set_filter(cairo.FILTER_BILINEAR)
    cr.paint()
    for name in ('off', 'soft', 'medium', 'strong'):
        canvas = cairo.ImageSurface(cairo.FORMAT_ARGB32, 280, 280)
        cr = cairo.Context(canvas)
        preset = module.SHADOW_PRESETS.get(name)
        result = module.make_sprite_shadow(sprite, 220, 220, 1, 1, preset)
        if result:
            shadow, pad = result
            cr.set_source_surface(shadow, 30 - pad, 30 - pad + preset['offset_y'])
            cr.paint()
        cr.set_source_surface(sprite, 30, 30)
        cr.paint()
        canvas.write_to_png(str(output / f'python-shadow-{name}.png'))


def render_hud_and_rings(module, output):
    snap = snapshot()
    for name, text in (('bubble-short', 'Hello there!'), ('bubble-korean', KOREAN)):
        surface, _ = module.Overlay._render_hud(None, 284, 330, 220, 1, 1, True, text, 'love', 'yarn', module.SHADOW_PRESETS['medium'])
        surface.write_to_png(str(output / f'python-{name}.png'))
    for kind in ('ctx', 'quota'):
        ring = module.RingWindow.__new__(module.RingWindow)
        ring.kind, ring.snap, ring.card_open = kind, snap, False
        for percent in (0, 37, 100):
            snap['context']['percent'] = percent
            snap['quota']['selected']['percent'] = percent
            surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 92, 92)
            ring.draw(None, cairo.Context(surface), 92, 92)
            surface.write_to_png(str(output / f'python-{kind}-{percent}.png'))
    snap['context']['percent'] = 37
    ring = module.RingWindow.__new__(module.RingWindow)
    ring.kind, ring.snap, ring.card_open = 'ctx', snap, True
    width, height = ring.dimensions()
    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, width, height)
    ring.draw(None, cairo.Context(surface), width, height)
    surface.write_to_png(str(output / 'python-ctx-card.png'))


def compare(output, name):
    py = cairo.ImageSurface.create_from_png(str(output / f'python-{name}.png'))
    rust = cairo.ImageSurface.create_from_png(str(output / f'rust-{name}.png'))
    width, height = py.get_width(), py.get_height()
    if (width, height) != (rust.get_width(), rust.get_height()):
        raise ValueError(f'{name}: differing dimensions')
    py.flush()
    rust.flush()
    p, r = bytes(py.get_data()), bytes(rust.get_data())
    alpha_offset = 3 if sys.byteorder == 'little' else 0
    alpha, color = 0, 0
    visible_alpha, visible_color, visible_pixels = 0, 0, 0
    for y in range(height):
        for x in range(width):
            pi, ri = y * py.get_stride() + x * 4, y * rust.get_stride() + x * 4
            is_visible = p[pi + alpha_offset] != 0 or r[ri + alpha_offset] != 0
            visible_pixels += int(is_visible)
            for channel in range(4):
                difference = abs(p[pi + channel] - r[ri + channel])
                if channel == alpha_offset:
                    alpha += difference
                    visible_alpha += difference * is_visible
                else:
                    color += difference
                    visible_color += difference * is_visible
    combined = cairo.ImageSurface(cairo.FORMAT_ARGB32, width * 2, height)
    cr = cairo.Context(combined)
    cr.set_source_surface(py, 0, 0)
    cr.paint()
    cr.set_source_surface(rust, width, 0)
    cr.paint()
    combined.write_to_png(str(output / f'cmp-{name}.png'))
    return {'alpha_mae': round(alpha / (width * height), 4),
            'premultiplied_rgb_mae': round(color / (width * height * 3), 4),
            'visible_alpha_mae': round(visible_alpha / max(visible_pixels, 1), 4),
            'visible_premultiplied_rgb_mae': round(visible_color / max(visible_pixels * 3, 1), 4),
            'visible_pixels': visible_pixels, 'width': width, 'height': height}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--frame', type=Path, default=Path.home() / '.gemini/config/plugins/gemini-chan/assets/states/coding_01.png')
    args = parser.parse_args()
    output = args.output.resolve()
    frame = args.frame.resolve(strict=True)
    output.mkdir(parents=True, exist_ok=True)
    subprocess.run(['cargo', 'run', '--offline', '-p', 'gc-overlay', '--example', 'visual_compare', '--', str(output), str(frame)], cwd=ROOT, check=True)
    module = legacy_module()
    render_shadows(module, output, frame)
    render_hud_and_rings(module, output)
    names = [f'shadow-{name}' for name in ('off', 'soft', 'medium', 'strong')] + ['bubble-short', 'bubble-korean'] + [f'{kind}-{pct}' for kind in ('ctx', 'quota') for pct in (0, 37, 100)] + ['ctx-card']
    metrics = {name: compare(output, name) for name in names}
    (output / 'metrics.json').write_text(json.dumps(metrics, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(metrics, indent=2))


if __name__ == '__main__':
    main()
