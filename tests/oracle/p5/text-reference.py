#!/usr/bin/python3
"""Generate Pango line starts from the real offscreen overlay text settings."""
import json
from importlib import import_module
from pathlib import Path

import cairo
import gi

gi.require_version('Pango', '1.0')
gi.require_version('PangoCairo', '1.0')
Pango = import_module('gi.repository.Pango')
PangoCairo = import_module('gi.repository.PangoCairo')


def reference(item):
    kind = item['kind']
    width, size, lines, weight, center = {
        'bubble': (248, 14.5, 3, Pango.Weight.SEMIBOLD, False),
        'card': (208, 13, 1, Pango.Weight.BOLD, False),
        'center': (50, 14, 1, Pango.Weight.BOLD, True),
    }[kind]
    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 512, 128)
    context = cairo.Context(surface)
    layout = PangoCairo.create_layout(context)
    layout.set_text(item['text'], -1)
    layout.set_width(width * Pango.SCALE)
    layout.set_wrap(Pango.WrapMode.WORD_CHAR)
    layout.set_ellipsize(Pango.EllipsizeMode.END)
    layout.set_height(-lines)
    layout.set_alignment(Pango.Alignment.CENTER if center else Pango.Alignment.LEFT)
    font = Pango.FontDescription('Sans')
    font.set_absolute_size(size * Pango.SCALE)
    font.set_weight(weight)
    layout.set_font_description(font)
    options = cairo.FontOptions()
    options.set_antialias(cairo.ANTIALIAS_GRAY)
    options.set_hint_style(cairo.HINT_STYLE_SLIGHT)
    options.set_hint_metrics(cairo.HINT_METRICS_ON)
    PangoCairo.context_set_font_options(layout.get_context(), options)
    PangoCairo.update_layout(context, layout)
    text = item['text'].encode('utf-8')
    return {**item, 'width': width, 'size': size, 'lines': lines,
            'center': center, 'weight': int(weight),
            'starts': [len(text[:line.start_index].decode('utf-8')) for line in layout.get_lines_readonly()],
            'ellipsized': layout.is_ellipsized(), 'missing': layout.get_unknown_glyphs_count()}


if __name__ == '__main__':
    items = json.loads(Path(__file__).with_name('text-input.json').read_text(encoding='utf-8'))
    print(json.dumps([reference(item) for item in items], ensure_ascii=False, separators=(',', ':')))
