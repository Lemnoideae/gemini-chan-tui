#!/usr/bin/env python3
from __future__ import annotations

import importlib
import json
import math
import os
import signal
import struct
import sys
from collections import OrderedDict
from collections.abc import Callable
from ctypes import CDLL
from typing import Protocol

import cairo
import gi

CDLL('libgtk4-layer-shell.so.0')
gi.require_version('Gtk', '4.0')
gi.require_version('Gtk4LayerShell', '1.0')
Gtk = importlib.import_module('gi.repository.Gtk')
Gdk = importlib.import_module('gi.repository.Gdk')
GLib = importlib.import_module('gi.repository.GLib')
Pango = importlib.import_module('gi.repository.Pango')
PangoCairo = importlib.import_module('gi.repository.PangoCairo')
Gtk4LayerShell = importlib.import_module('gi.repository.Gtk4LayerShell')
Gio = importlib.import_module('gi.repository.Gio')
try:
    GLibUnix = importlib.import_module('gi.repository.GLibUnix')
except ImportError:
    GLibUnix = None
gi.require_foreign('cairo')


def _load_tray():
    overlay_dir = os.path.dirname(os.path.abspath(__file__))
    if overlay_dir not in sys.path:
        sys.path.insert(0, overlay_dir)
    from tray import StatusNotifierTray
    return StatusNotifierTray


StatusNotifierTray = _load_tray()

MAX_CACHE = 260


def send(value):
    try:
        sys.stdout.write(json.dumps(value, ensure_ascii=False) + '\n')
        sys.stdout.flush()
    except (BrokenPipeError, OSError):
        loop.quit()


def sprite_dimensions(size, src_w, src_h, max_width=None):
    if src_w <= 0 or src_h <= 0:
        return max(1, int(size)), max(1, int(size))
    scale = size / src_h
    if max_width is not None and max_width > 0:
        scale = min(scale, max_width / src_w)
    return max(1, round(src_w * scale)), max(1, round(src_h * scale))


BUBBLE_TOP_PAD = 10
BUBBLE_H = 66
SPRITE_TOP = BUBBLE_TOP_PAD + BUBBLE_H + 10
BOTTOM_PAD = 24
RING_SHADOW_PAD = 10
RING_BADGE = 76
RING_CELL = RING_BADGE + 16
RING_CIRCLE_INSET = 7
RING_CARD_W = 232
RING_CARD_GAP = 8
EDGE_DOCK_TOLERANCE = 4
SHADOW_PRESETS = {
    'off': None,
    'soft': {'alpha': 0.24, 'offset_y': 3, 'radius': 6, 'layers': 4, 'downscale': 3},
    'medium': {'alpha': 0.40, 'offset_y': 5, 'radius': 10, 'layers': 6, 'downscale': 4},
    'strong': {'alpha': 0.58, 'offset_y': 7, 'radius': 14, 'layers': 8, 'downscale': 5},
}
SHADOW_COLOR = (10 / 255, 14 / 255, 24 / 255)


def shadow_preset(cfg):
    name = (cfg or {}).get('shadow', 'medium')
    return SHADOW_PRESETS[name] if name in SHADOW_PRESETS else SHADOW_PRESETS['medium']


def overlay_width(sprite_w):
    return max(284, sprite_w + 24)


def overlay_height(size):
    return size + SPRITE_TOP + BOTTOM_PAD


def bubble_rect(width):
    bw = min(width - 16, 268)
    return (width - bw) // 2, BUBBLE_TOP_PAD, bw, BUBBLE_H


def monitor_geometry(window):
    try:
        surface = window.get_surface()
        display = Gdk.Display.get_default()
        if surface is None or display is None:
            return None
        monitor = display.get_monitor_at_surface(surface)
        if monitor is None:
            return None
        geometry = monitor.get_geometry()
        return (geometry.width, geometry.height) if geometry.width > 0 and geometry.height > 0 else None
    except (AttributeError, TypeError, GLib.Error):
        return None


def clamp_overlay_margins(margin_x, margin_y, anchor, width, height, monitor_size=None):
    """Clamp so the speech-bubble box (left/right/top) and the window bottom stay on the desktop."""
    bx, by, bw, _bh = bubble_rect(width)
    right_pad = width - (bx + bw)
    mon_w, mon_h = monitor_size if monitor_size else (None, None)
    if anchor.endswith('right'):
        min_x, max_x = -right_pad, (mon_w - (width - bx) if mon_w is not None else None)
    else:
        min_x, max_x = -bx, (mon_w - (bx + bw) if mon_w is not None else None)
    if anchor.startswith('top'):
        min_y, max_y = -by, (mon_h - height if mon_h is not None else None)
    else:
        min_y, max_y = 0, (mon_h - (height - by) if mon_h is not None else None)
    if max_x is not None:
        max_x = max(min_x, max_x)
    if max_y is not None:
        max_y = max(min_y, max_y)
    x = max(min_x, round(margin_x))
    y = max(min_y, round(margin_y))
    if max_x is not None:
        x = min(max_x, x)
    if max_y is not None:
        y = min(max_y, y)
    return x, y


def ring_visible_rect(ring, card=None):
    """Tight bounding box around the visible ring circle (and open detail card), excluding transparent padding."""
    rx, ry, rw, rh = ring
    cx0, cy0 = rx + RING_CIRCLE_INSET, ry + RING_CIRCLE_INSET
    cx1, cy1 = rx + rw - RING_CIRCLE_INSET, ry + rh - RING_CIRCLE_INSET
    if card is None:
        return cx0, cy0, cx1 - cx0, cy1 - cy0
    kx, ky, kw, kh = card
    x0, y0 = min(cx0, kx), min(cy0, ky)
    return x0, y0, max(cx1, kx + kw) - x0, max(cy1, ky + kh) - y0


def clamp_ring_margins(margin_x, margin_y, anchor, width, height, visible_rect, monitor_size=None):
    """Clamp ring margins so the visible badge/card stays inside desktop edges across all four anchors."""
    vx, vy, vw, vh = visible_rect
    right_pad = width - (vx + vw)
    bottom_pad = height - (vy + vh)
    mon_w, mon_h = monitor_size if monitor_size else (None, None)
    if anchor.endswith('right'):
        min_x, max_x = -right_pad, (mon_w - (width - vx) if mon_w is not None else None)
    else:
        min_x, max_x = -vx, (mon_w - (vx + vw) if mon_w is not None else None)
    if anchor.startswith('top'):
        min_y, max_y = -vy, (mon_h - (vy + vh) if mon_h is not None else None)
    else:
        min_y, max_y = -bottom_pad, (mon_h - (height - vy) if mon_h is not None else None)
    if max_x is not None:
        max_x = max(min_x, max_x)
    if max_y is not None:
        max_y = max(min_y, max_y)
    x = max(min_x, round(margin_x))
    y = max(min_y, round(margin_y))
    if max_x is not None:
        x = min(max_x, x)
    if max_y is not None:
        y = min(max_y, y)
    return x, y


def apply_clamped_drag_delta(current_margin, residual, dx, dy, anchor, set_margins):
    """Apply GtkGestureDrag (dx, dy) without accumulating clamped overhang into margins or residuals."""
    old_x, old_y = current_margin
    rx, ry = residual
    sign_x = -1 if anchor.endswith('right') else 1
    sign_y = -1 if anchor.startswith('bottom') else 1
    desired_x = round(old_x + sign_x * (dx - rx))
    desired_y = round(old_y + sign_y * (dy - ry))
    result = set_margins(desired_x, desired_y)
    new_x, new_y = (desired_x, desired_y) if result is None else result
    next_rx = dx - sign_x * (new_x - old_x) if new_x != desired_x else 0.0
    next_ry = dy - sign_y * (new_y - old_y) if new_y != desired_y else 0.0
    return (next_rx, next_ry)


def right_edge_metrics(margin_x, anchor, width, monitor_size=None, tolerance=EDGE_DOCK_TOLERANCE):
    """Return (docked, desktop_right_x in window-local coordinates)."""
    bx, _by, bw, _bh = bubble_rect(width)
    if anchor.endswith('right'):
        dist_right = margin_x + (width - (bx + bw))
        desktop_right_x = width + margin_x
    elif monitor_size:
        dist_right = monitor_size[0] - (margin_x + bx + bw)
        desktop_right_x = monitor_size[0] - margin_x
    else:
        return False, None
    return dist_right <= tolerance, desktop_right_x


def draw_rounded_shadow(cr, x, y, w, h, r, preset):
    if not preset:
        return
    layers = preset['layers']
    radius = preset['radius']
    cr.save()
    for i in range(layers):
        grow = radius * (i / max(1, layers - 1)) - radius * 0.35
        gx, gy, gw, gh = x - grow, y + preset['offset_y'] - grow, w + 2 * grow, h + 2 * grow
        if gw <= 0 or gh <= 0:
            continue
        rounded(cr, gx, gy, gw, gh, max(0, r + grow))
        cr.set_source_rgba(*SHADOW_COLOR, preset['alpha'] / layers * 1.6)
        cr.fill()
    cr.restore()
    cr.new_path()


def draw_circle_shadow(cr, cx, cy, r, preset):
    if not preset:
        return
    layers = preset['layers']
    radius = preset['radius']
    cr.save()
    for i in range(layers):
        grow = radius * (i / max(1, layers - 1)) - radius * 0.35
        if r + grow <= 0:
            continue
        cr.new_path()
        cr.arc(cx, cy + preset['offset_y'], r + grow, 0, 2 * math.pi)
        cr.set_source_rgba(*SHADOW_COLOR, preset['alpha'] / layers * 1.6)
        cr.fill()
    cr.restore()
    cr.new_path()


def make_sprite_shadow(surface, draw_w, draw_h, scale_x, scale_y, preset):
    """Soft silhouette shadow of a scaled sprite; returns (surface, pad) in logical units, or None."""
    if not preset or surface is None:
        return None
    pad = math.ceil(preset['radius'] + preset['offset_y'])
    pad_px_x, pad_px_y = math.ceil(pad * scale_x), math.ceil(pad * scale_y)
    src_w, src_h = surface.get_width(), surface.get_height()
    full_w, full_h = src_w + 2 * pad_px_x, src_h + 2 * pad_px_y
    down = max(1, int(preset['downscale']))
    small_w, small_h = max(1, math.ceil(full_w / down)), max(1, math.ceil(full_h / down))
    try:
        small = cairo.ImageSurface(cairo.FORMAT_ARGB32, small_w, small_h)
        sc = cairo.Context(small)
        sc.scale(small_w / full_w, small_h / full_h)
        sc.translate(pad_px_x, pad_px_y)
        # The sprite carries a device scale; undo it so we sample raw pixels.
        sc.scale(*surface.get_device_scale())
        sc.set_source_surface(surface, 0, 0)
        sc.get_source().set_filter(cairo.FILTER_BILINEAR)
        sc.paint()
        blurred = small
        for _ in range(2):
            previous, blurred = blurred, cairo.ImageSurface(cairo.FORMAT_ARGB32, small_w, small_h)
            bc = cairo.Context(blurred)
            bc.set_operator(cairo.OPERATOR_ADD)
            for dx, dy in ((-1, 0), (1, 0), (0, -1), (0, 1)):
                bc.set_source_surface(previous, dx, dy)
                bc.paint_with_alpha(0.25)
        shadow = cairo.ImageSurface(cairo.FORMAT_ARGB32, full_w, full_h)
        fc = cairo.Context(shadow)
        fc.scale(full_w / small_w, full_h / small_h)
        fc.set_source_surface(blurred, 0, 0)
        fc.get_source().set_filter(cairo.FILTER_BILINEAR)
        fc.paint()
        fc.identity_matrix()
        fc.set_operator(cairo.OPERATOR_IN)
        fc.set_source_rgba(*SHADOW_COLOR, preset['alpha'])
        fc.paint()
    except cairo.Error:
        return None
    shadow.set_device_scale(scale_x, scale_y)
    return shadow, pad


def resolve_scale_factor(widget, cr=None):
    if cr is not None:
        try:
            scale = max(cr.get_target().get_device_scale())
            if math.isfinite(scale) and scale > 1:
                return scale
        except (AttributeError, TypeError, ValueError):
            pass
    if widget is not None:
        try:
            native = widget.get_native()
            surface = native.get_surface() if native else None
            scale = surface.get_scale() if surface else None
            if scale is not None and math.isfinite(scale) and scale > 0:
                return max(1.0, scale)
        except (AttributeError, TypeError, ValueError):
            pass
        try:
            scale = widget.get_scale_factor()
            if math.isfinite(scale):
                return max(1.0, scale)
        except (AttributeError, TypeError, ValueError):
            pass
    return 1.0


def rounded(cr, x, y, w, h, r):
    r = min(r, w / 2, h / 2)
    cr.new_sub_path()
    for cx, cy, angle in ((x + w - r, y + r, -90), (x + w - r, y + h - r, 0), (x + r, y + h - r, 90), (x + r, y + r, 180)):
        cr.arc(cx, cy, r, math.radians(angle), math.radians(angle + 90))
    cr.close_path()


def text(cr, value, x, y, width, size: float = 10, center=False, lines=1, weight=None):
    layout = PangoCairo.create_layout(cr)
    layout.set_text(str(value or ''), -1)
    layout.set_width(int(width * Pango.SCALE))
    layout.set_wrap(Pango.WrapMode.WORD_CHAR)
    layout.set_ellipsize(Pango.EllipsizeMode.END)
    layout.set_height(-lines)
    layout.set_alignment(Pango.Alignment.CENTER if center else Pango.Alignment.LEFT)
    desc = Pango.FontDescription('Sans')
    desc.set_absolute_size(size * Pango.SCALE)
    if weight is not None:
        desc.set_weight(weight)
    layout.set_font_description(desc)
    if hasattr(layout, 'get_context'):
        options = cairo.FontOptions()
        options.set_antialias(cairo.ANTIALIAS_GRAY)
        options.set_hint_style(cairo.HINT_STYLE_SLIGHT)
        options.set_hint_metrics(cairo.HINT_METRICS_ON)
        PangoCairo.context_set_font_options(layout.get_context(), options)
    PangoCairo.update_layout(cr, layout)
    cr.move_to(x, y)
    PangoCairo.show_layout(cr, layout)
    cr.new_path()


LANG_OPTIONS = (('ko', '한국어'), ('en', 'English'), ('ja', '日本語'), ('zh', '简体中文'), ('zh-TW', '繁體中文'))


def ring_display(cfg, kind):
    mode = cfg.get('ctxRingDisplay' if kind == 'ctx' else 'quotaRingDisplay')
    return mode if mode in ('always', 'click', 'hidden') else ('always' if cfg.get('showCtx' if kind == 'ctx' else 'showQuota', True) else 'hidden')


def has_click_rings(cfg):
    return bool(cfg.get('showCharacter', True)) and any(ring_display(cfg, kind) == 'click' for kind in ('ctx', 'quota'))


def build_menu_spec(snap):
    labels = snap.get('labels') or {}
    cfg = snap.get('overlayConfig') or {}
    config = snap.get('config') or {}
    quota = snap.get('quota') or {}
    toy = snap.get('toy') or {}

    def label(key):
        return labels.get(key, key)

    def item(key, kind='normal', command=None, checked=False, children=None, title=None):
        return {'id': key, 'label': title if title is not None else label(key), 'kind': kind,
                'checked': bool(checked), 'command': command, 'children': children or []}

    def patch(field, value):
        return {'type': 'set_config', 'patch': {field: value}}

    def submenu(key, children):
        return item(key, 'submenu', children=children)

    def choices(key, values, current, field):
        return submenu(key, [item(f'{key}.{value}', 'radio', patch(field, value), current == value,
                                  title=label(f'{key}.{value}') if key in ('anchor', 'shadow') else str(value)) for value in values])

    visible = snap.get('characterVisible', True)
    widgets = [item(key, 'check', patch(field, not cfg.get(field, True)), cfg.get(field, True))
               for key, field in (('character', 'showCharacter'), ('bubble', 'showBubble'))]
    for kind, field in (('ctx', 'ctxRingDisplay'), ('quota', 'quotaRingDisplay')):
        widgets.append(submenu(kind, [item(f'{kind}.{mode}', 'radio', patch(field, mode), ring_display(cfg, kind) == mode,
                                          title=label('ringDisplay.' + mode)) for mode in ('always', 'click', 'hidden')]))
    poses = [item('pose.auto', 'radio', {'type': 'select_pose', 'poseId': None}, not config.get('pinned'), title=label('auto'))]
    for group in ('work', 'reaction', 'vibe'):
        children = [item('pose.' + action['id'], 'radio', {'type': 'select_pose', 'poseId': action['id']}, config.get('pinned') == action['id'], title=action.get('label', action['id']))
                    for action in snap.get('actions', []) if action.get('group', 'vibe') == group and action.get('id')]
        poses.append(submenu('poseGroup.' + group, children))
    actions = [item(key, command={'type': 'action', 'name': action}) for key, action in (('pet', 'pet'), ('poke', 'poke'), ('feed', 'feed'), ('next', 'pin_next'))]
    if labels.get('popBubble'):
        actions.append(item('popBubble', command={'type': 'pop_bubble'}))
    toys = [item(key, 'radio', {'type': 'set_toy', 'kind': value}, toy.get('kind') == value) for key, value in (('toyNone', None), ('toyFeather', 'feather'), ('toyYarn', 'yarn'))]
    pools = [item('pool.auto', 'radio', {'type': 'set_quota_pool', 'poolId': None}, not quota.get('selection'), title=label('auto'))]
    pools += [item('pool.' + pool['id'], 'radio', {'type': 'set_quota_pool', 'poolId': pool['id']}, quota.get('selection') == pool['id'], title=pool.get('label') or pool['id']) for pool in quota.get('pools', []) if pool.get('id')]
    pools += [item('pool.separator', 'separator'), item('refreshQuota', command={'type': 'action', 'name': 'refresh_quota'})]
    skins = [item('skin.auto', 'radio', {'type': 'set_skin', 'skinId': 'auto'}, config.get('skin', 'auto') == 'auto', title=label('skinAuto'))]
    skins += [item('skin.' + skin['id'], 'radio', {'type': 'set_skin', 'skinId': skin['id']}, config.get('skin', 'auto') == skin['id'], title=skin.get('label') or (label('skinDefault') if skin['id'] == 'default' else skin.get('name', skin['id']))) for skin in snap.get('availableSkins', []) if skin.get('id')]
    languages = [item('language.' + lang, 'radio', {'type': 'set_language', 'language': lang}, config.get('language', 'ko') == lang, title=title) for lang, title in LANG_OPTIONS]
    return [item('visibility', command={'type': 'set_visibility', 'mode': 'toggle'}, title=label('hide' if visible else 'show')),
            item('alwaysShow', 'check', {'type': 'set_always_show', 'enabled': not cfg.get('alwaysShow', False)}, cfg.get('alwaysShow', False)),
            submenu('widgets', widgets), item('separator.1', 'separator'),
            item('auto', 'check', {'type': 'action', 'name': 'auto'}, config.get('autoMode', True)),
            submenu('poses', poses), submenu('actions', actions), submenu('toy', toys), submenu('skin', skins), item('separator.2', 'separator'),
            submenu('quotaPool', pools),
            submenu('ctxReadout', [item(value, 'radio', patch('ctxReadout', value), cfg.get('ctxReadout', 'percent') == value) for value in ('percent', 'tokens')]),
            choices('size', (160, 220, 280, 360), cfg.get('size', 220), 'size'),
            choices('shadow', ('off', 'soft', 'medium', 'strong'), cfg.get('shadow', 'medium'), 'shadow'),
            choices('anchor', ('bottom-right', 'bottom-left', 'top-right', 'top-left'), cfg.get('anchor', 'bottom-right'), 'anchor'),
            submenu('layer', [item(value, 'radio', patch('layer', value), cfg.get('layer', 'top') == value) for value in ('top', 'overlay')]),
            item('resetPositions', command={'type': 'reset_positions'}), submenu('language', languages),
            item('separator.3', 'separator'), item('quit', command={'type': 'quit'})]


def build_popover_menu(menu_spec, on_command):
    group = Gio.SimpleActionGroup()

    def build(items):
        model = Gio.Menu()
        section = Gio.Menu()
        has_separator = any(entry.get('kind') == 'separator' for entry in items)
        for entry in items:
            kind = entry.get('kind', 'normal')
            if kind == 'separator':
                if section.get_n_items():
                    model.append_section(None, section)
                    section = Gio.Menu()
                continue
            if kind == 'submenu':
                section.append_submenu(entry.get('label', ''), build(entry.get('children', [])))
                continue
            name = f'a{len(group.list_actions())}'
            if kind in ('check', 'radio'):
                action = Gio.SimpleAction.new_stateful(name, None, GLib.Variant.new_boolean(bool(entry.get('checked'))))
            else:
                action = Gio.SimpleAction.new(name, None)
            command = entry.get('command')
            action.connect('activate', lambda _action, _parameter, command=command: on_command(command))
            group.add_action(action)
            section.append(entry.get('label', ''), 'overlay.' + name)
        if has_separator:
            if section.get_n_items():
                model.append_section(None, section)
            return model
        return section

    return build(menu_spec), group


def build_tray_menu_spec(snap):
    """Flatten build_menu_spec to at most one submenu level for COSMIC's status-area menu."""
    flat = []
    for entry in build_menu_spec(snap):
        if entry.get('id') == 'poses':
            flat.extend(entry.get('children', []))
            continue
        if entry.get('id') == 'widgets':
            children = entry.get('children', [])
            flat.append({**entry, 'children': [child for child in children if child.get('kind') != 'submenu']})
            flat.extend(child for child in children if child.get('kind') == 'submenu')
            continue
        flat.append(entry)
    return flat


def _disable_popover_autohide(widget):
    """COSMIC rejects xdg_popup.grab for layer-shell windows without keyboard focus, so disable autohide on the whole tree."""
    stack = [widget]
    while stack:
        node = stack.pop()
        if callable(getattr(node, 'set_autohide', None)):
            node.set_autohide(False)
        if not isinstance(node, Gtk.Widget):
            continue
        child = node.get_first_child()
        while isinstance(child, Gtk.Widget):
            stack.append(child)
            child = child.get_next_sibling()


class PopoverWidget(Protocol):
    def get_visible(self) -> bool: ...
    def popdown(self) -> None: ...
    def unparent(self) -> None: ...


class OverlayArea(Protocol):
    def insert_action_group(self, name: str, group: object) -> None: ...
    def add_controller(self, controller: object) -> None: ...
    def add_tick_callback(self, callback: Callable[..., object]) -> object: ...
    def queue_draw(self) -> None: ...
    def set_content_height(self, height: int) -> None: ...
    def set_content_width(self, width: int) -> None: ...
    def set_draw_func(self, callback: Callable[..., object]) -> None: ...


class OverlaySurface(Protocol):
    def set_input_region(self, region: object) -> None: ...


class OverlayWindow(Protocol):
    def connect(self, signal: str, callback: Callable[..., object]) -> object: ...
    def get_surface(self) -> OverlaySurface: ...
    def get_visible(self) -> bool: ...
    def set_child(self, child: object) -> None: ...
    def set_default_size(self, width: int, height: int) -> None: ...
    def set_visible(self, visible: bool) -> None: ...


class PopoverHost:
    """Context-menu lifecycle shared by the character overlay and both ring windows."""
    area: OverlayArea
    window: OverlayWindow
    snap: dict
    popover: PopoverWidget | None = None
    popover_peers: Callable[[], list[PopoverHost]] | None = None
    _popover_saw_active = False
    _suppress_tap = False

    def _popover_peers(self) -> list[PopoverHost]:
        peers = self.popover_peers
        found = peers() if peers is not None else None
        return found or [self]

    def _popover_open(self):
        popover = self.popover
        return popover is not None and bool(popover.get_visible())

    def _popdown_own(self):
        popover = self.popover
        if popover is not None and popover.get_visible():
            popover.popdown()

    def dismiss_popovers(self):
        dismissed = False
        for peer in self._popover_peers():
            if peer._popover_open():
                peer._popdown_own()
                dismissed = True
        return dismissed

    def _connect_popover_focus(self):
        self.window.connect('notify::is-active', self._popover_active_changed)

    def _popover_active_changed(self, window, _pspec=None):
        if not self._popover_open():
            return
        if window.is_active():
            self._popover_saw_active = True
        elif self._popover_saw_active:
            self._popdown_own()

    def _begin_pointer_press(self):
        """Close any open menu; return True when the press only dismissed one."""
        self._suppress_tap = self.dismiss_popovers()
        return self._suppress_tap

    def open_popover(self, x, y):
        for peer in self._popover_peers():
            if peer is not self:
                peer._popdown_own()
        if self.popover:
            self.popover.unparent()
        holder = []

        def on_command(command):
            if holder:
                holder[0].popdown()
            send(command)

        menu, group = build_popover_menu(build_menu_spec(self.snap), on_command)
        self.area.insert_action_group('overlay', group)
        popover = Gtk.PopoverMenu.new_from_model_full(menu, Gtk.PopoverMenuFlags.NESTED)
        holder.append(popover)
        self.popover = popover
        popover.set_parent(self.area)
        _disable_popover_autohide(popover)
        rect = Gdk.Rectangle()
        rect.x, rect.y, rect.width, rect.height = int(x), int(y), 1, 1
        popover.set_pointing_to(rect)
        key = Gtk.EventControllerKey.new()
        key.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
        key.connect('key-pressed', lambda _controller, keyval, _keycode, _state: (popover.popdown(), True)[1] if keyval == Gdk.KEY_Escape else False)
        popover.add_controller(key)
        popover.connect('closed', self._popover_closed)
        self._popover_saw_active = False
        Gtk4LayerShell.set_keyboard_mode(self.window, Gtk4LayerShell.KeyboardMode.ON_DEMAND)
        popover.popup()

    def _popover_closed(self, _popover):
        self._popover_saw_active = False
        Gtk4LayerShell.set_keyboard_mode(self.window, Gtk4LayerShell.KeyboardMode.NONE)


def default_ring_margins(kind, anchor, char_margin_x, char_margin_y, char_w, char_h, ring_w=76, ring_h=76):
    del anchor, char_h, ring_h
    return (max(0, round(char_margin_x + char_w + 10 + (ring_w + 10 if kind == 'quota' else 0))), max(0, round(char_margin_y + 8)))


def draw_ring_badge(cr, cx, cy, percent, title, accent_color, track_color, value_text=None, shadow=None):
    cr.save()
    draw_circle_shadow(cr, cx, cy, 31, shadow)
    cr.new_path()
    cr.arc(cx, cy, 31, 0, 2 * math.pi)
    cr.set_source_rgb(22 / 255, 26 / 255, 35 / 255)
    cr.fill_preserve()
    cr.set_source_rgb(75 / 255, 82 / 255, 101 / 255)
    cr.set_line_width(1)
    cr.stroke()
    cr.set_line_width(5)
    cr.set_line_cap(cairo.LINE_CAP_ROUND)
    cr.set_source_rgb(*track_color)
    cr.new_path()
    cr.arc(cx, cy, 27, 0, 2 * math.pi)
    cr.stroke()
    if isinstance(percent, (int, float)) and math.isfinite(percent):
        pct = max(0, min(100, percent))
        if pct > 0:
            cr.new_path()
            cr.set_source_rgb(*accent_color)
            cr.arc(cx, cy, 27, -math.pi / 2, -math.pi / 2 + 2 * math.pi * pct / 100)
            cr.stroke()
        label = f'{pct:.0f}%'
    else:
        label = '–'
    cr.new_path()
    cr.set_source_rgb(*accent_color)
    cr.arc(cx, cy - 27, 2.5, 0, 2 * math.pi)
    cr.fill()
    cr.set_source_rgb(0.95, 0.97, 0.99)
    text(cr, value_text if value_text is not None else label, cx - 25, cy - 14, 50, 14, True, weight=Pango.Weight.BOLD)
    cr.set_source_rgb(0.7, 0.74, 0.8)
    text(cr, title, cx - 25, cy + 3, 50, 9.5, True)
    cr.restore()
    cr.new_path()


class RingWindow(PopoverHost):
    def __init__(self, kind):
        self.kind = kind
        self.pos_field = 'ctxPos' if kind == 'ctx' else 'quotaPos'
        self.snap = {}
        self.card_open = False
        self.dragging = False
        self.current_margin = (0, 0)
        self.pending_position = None
        self.old_position = None
        self.shell_layout = None
        self.margin_layout = None
        self.size_layout = None
        self.popover = None
        self.popover_peers: Callable[[], list[PopoverHost]] | None = None
        self.pending_drag = None
        self.drag_tick_id = 0
        self.draw_key = None
        self.drag_origin = (0, 0)
        self.drag_residual = (0.0, 0.0)
        self.window = Gtk.Window()
        Gtk4LayerShell.init_for_window(self.window)
        Gtk4LayerShell.set_namespace(self.window, 'gemini-chan-overlay-' + kind)
        Gtk4LayerShell.set_keyboard_mode(self.window, Gtk4LayerShell.KeyboardMode.NONE)
        Gtk4LayerShell.set_exclusive_zone(self.window, 0)
        self.area = Gtk.DrawingArea()
        self.area.set_draw_func(self.draw)
        self.window.set_child(self.area)
        self.window.connect('realize', self.realized)
        self._connect_popover_focus()
        drag = Gtk.GestureDrag.new()
        drag.set_button(1)
        drag.connect('drag-begin', self.drag_begin)
        drag.connect('drag-update', self.drag_update)
        drag.connect('drag-end', self.drag_end)
        drag.connect('cancel', self.drag_cancel)
        self.area.add_controller(drag)
        for button, callback in ((2, self.middle_click), (3, self.right_click)):
            gesture = Gtk.GestureClick.new()
            gesture.set_button(button)
            gesture.connect('pressed', callback)
            self.area.add_controller(gesture)
        scroll = Gtk.EventControllerScroll.new(Gtk.EventControllerScrollFlags.VERTICAL)
        scroll.connect('scroll', self.scroll)
        self.area.add_controller(scroll)

    def dimensions(self):
        if not self.card_open:
            return RING_CELL, RING_CELL
        pools = (self.snap.get('quota') or {}).get('pools') or []
        card_h = 150 if self.kind == 'ctx' else max(100, 52 + len(pools) * 42)
        return RING_CARD_W + 2 * RING_SHADOW_PAD, RING_CELL + RING_CARD_GAP + card_h + RING_SHADOW_PAD

    def rectangles(self):
        """Input-sensitive boxes (badge body and card body), excluding transparent shadow padding."""
        width, height = self.dimensions()
        anchor = (self.snap.get('overlayConfig') or {}).get('anchor', 'bottom-right')
        inset = (RING_CELL - RING_BADGE) // 2
        x = width - RING_CELL + inset if anchor.endswith('right') else inset
        y = height - RING_CELL + inset if anchor.startswith('bottom') else inset
        ring = (x, y, RING_BADGE, RING_BADGE)
        card = None
        if self.card_open:
            card_h = height - (RING_CELL + RING_CARD_GAP + RING_SHADOW_PAD)
            card = (RING_SHADOW_PAD, RING_SHADOW_PAD if anchor.startswith('bottom') else RING_CELL + RING_CARD_GAP, RING_CARD_W, card_h)
        return ring, card

    def update_region(self, *_args):
        surface = self.window.get_surface()
        if surface is not None:
            region = cairo.Region()
            for box in self.rectangles():
                if box:
                    region.union(cairo.RectangleInt(*box))
            surface.set_input_region(region)
        return False

    def resize(self, force_draw=True):
        width, height = self.dimensions()
        layout = (width, height, (self.snap.get('overlayConfig') or {}).get('anchor', 'bottom-right'))
        if layout != self.size_layout:
            self.area.set_content_width(width)
            self.area.set_content_height(height)
            self.window.set_default_size(width, height)
            self.size_layout = layout
            GLib.idle_add(self.update_region)
            force_draw = True
        if force_draw:
            self.area.queue_draw()

    def _draw_key(self):
        snap = self.snap
        cfg = snap.get('overlayConfig') or {}
        anchor = cfg.get('anchor', 'bottom-right')
        labels = snap.get('labels') or {}
        if self.kind == 'ctx':
            context = snap.get('context') or {}
            return (self.card_open, anchor, cfg.get('shadow', 'medium'), cfg.get('ctxReadout', 'percent'), context.get('available'), context.get('percent'), context.get('usedText'), context.get('limitText'), context.get('cacheHitPct'), snap.get('modelName'), context.get('modelName'), labels.get('ctxCardTitle'), labels.get('noData'), labels.get('cacheHit'))
        quota = snap.get('quota') or {}
        selected = quota.get('selected') or {}
        return (self.card_open, anchor, cfg.get('shadow', 'medium'), quota.get('lowQuota'), selected.get('id'), selected.get('percent'), tuple((pool.get('id'), pool.get('percent'), pool.get('countdown')) for pool in (quota.get('pools') or [])), labels.get('quotaCardTitle'), labels.get('noData'))

    def realized(self, *_args):
        self.update_region()
        if not self.dragging:
            self.margin_layout = None
            self.set_margins(*self.current_margin)

    def set_margins(self, x, y):
        anchor = (self.snap.get('overlayConfig') or {}).get('anchor', 'bottom-right')
        width, height = self.dimensions()
        visible = ring_visible_rect(*self.rectangles())
        x, y = clamp_ring_margins(x, y, anchor, width, height, visible, monitor_geometry(self.window))
        if (anchor, x, y) != self.margin_layout:
            Gtk4LayerShell.set_margin(self.window, Gtk4LayerShell.Edge.RIGHT if anchor.endswith('right') else Gtk4LayerShell.Edge.LEFT, x)
            Gtk4LayerShell.set_margin(self.window, Gtk4LayerShell.Edge.BOTTOM if anchor.startswith('bottom') else Gtk4LayerShell.Edge.TOP, y)
            self.margin_layout = (anchor, x, y)
        self.current_margin = (x, y)
        return self.current_margin

    def observe_snapshot(self, snap):
        if self.pending_position is not None and (snap.get('overlayConfig') or {}).get(self.pos_field) == self.pending_position:
            self.pending_position = None

    def sync(self, snap, char_x, char_y, char_w, char_h, rings_revealed=False):
        self.snap = snap
        cfg = snap.get('overlayConfig') or {}
        anchor = cfg.get('anchor', 'bottom-right')
        layout = (anchor, cfg.get('layer', 'top'))
        if layout != self.shell_layout:
            Gtk4LayerShell.set_layer(self.window, Gtk4LayerShell.Layer.OVERLAY if cfg.get('layer') == 'overlay' else Gtk4LayerShell.Layer.TOP)
            for edge, enabled in ((Gtk4LayerShell.Edge.TOP, anchor.startswith('top')), (Gtk4LayerShell.Edge.BOTTOM, anchor.startswith('bottom')), (Gtk4LayerShell.Edge.LEFT, anchor.endswith('left')), (Gtk4LayerShell.Edge.RIGHT, anchor.endswith('right'))):
                Gtk4LayerShell.set_anchor(self.window, edge, enabled)
            self.shell_layout = layout
        pos = cfg.get(self.pos_field)
        if self.pending_position is not None:
            if pos == self.pending_position:
                self.pending_position = None
            elif pos == self.old_position:
                pos = self.pending_position
            else:
                self.pending_position = None
        if not self.dragging:
            margins = (pos['marginX'], pos['marginY']) if isinstance(pos, dict) else default_ring_margins(self.kind, anchor, char_x, char_y, char_w, char_h)
            self.set_margins(*margins)
        key = self._draw_key()
        self.resize(force_draw=key != getattr(self, 'draw_key', None))
        self.draw_key = key
        mode = ring_display(cfg, self.kind)
        visible = bool(snap.get('characterVisible')) and (mode == 'always' or (mode == 'click' and rings_revealed))
        if self.window.get_visible() != visible:
            self.window.set_visible(visible)

    def _apply_drag_delta(self, dx, dy):
        anchor = (self.snap.get('overlayConfig') or {}).get('anchor', 'bottom-right')
        self.drag_residual = apply_clamped_drag_delta(
            self.current_margin,
            getattr(self, 'drag_residual', (0.0, 0.0)),
            dx,
            dy,
            anchor,
            self.set_margins,
        )

    def _flush_drag(self, _widget, _clock):
        self.drag_tick_id = 0
        pending = getattr(self, 'pending_drag', None)
        self.pending_drag = None
        if self.dragging and pending is not None:
            self._apply_drag_delta(*pending)
        return GLib.SOURCE_REMOVE

    def _cancel_drag_tick(self):
        tick_id = getattr(self, 'drag_tick_id', 0)
        if tick_id:
            remove_cb = getattr(self.area, 'remove_tick_callback', None)
            if callable(remove_cb):
                remove_cb(tick_id)
            self.drag_tick_id = 0

    def _finish_drag_motion(self):
        self._cancel_drag_tick()
        pending = getattr(self, 'pending_drag', None)
        self.pending_drag = None
        if self.dragging and pending is not None:
            self._apply_drag_delta(*pending)

    def drag_begin(self, _gesture, _x, _y):
        self._begin_pointer_press()
        self.dragging = False
        self.pending_drag = None
        self.drag_residual = (0.0, 0.0)
        self.old_position = (self.snap.get('overlayConfig') or {}).get(self.pos_field)

    def drag_update(self, _gesture, dx, dy):
        if not self.dragging and math.hypot(dx, dy) <= 5:
            return
        self.dragging = True
        get_frame_clock = getattr(self.area, 'get_frame_clock', None)
        clock = get_frame_clock() if callable(get_frame_clock) else None
        if isinstance(clock, Gdk.FrameClock):
            self.pending_drag = (dx, dy)
            if not getattr(self, 'drag_tick_id', 0):
                self.drag_tick_id = self.area.add_tick_callback(self._flush_drag)
        else:
            self._apply_drag_delta(dx, dy)

    def drag_end(self, _gesture, _dx, _dy):
        self._finish_drag_motion()
        if self.dragging:
            self.dragging = False
            self._suppress_tap = False
            self.pending_position = {'marginX': self.current_margin[0], 'marginY': self.current_margin[1]}
            send({'type': 'set_config', 'patch': {self.pos_field: self.pending_position}})
        elif self._suppress_tap:
            self._suppress_tap = False
        else:
            self.card_open = not self.card_open
            self.resize(force_draw=True)
            pos = (self.snap.get('overlayConfig') or {}).get(self.pos_field)
            if isinstance(pos, dict) and 'marginX' in pos and 'marginY' in pos:
                self.set_margins(pos['marginX'], pos['marginY'])
            else:
                self.set_margins(*self.current_margin)

    def drag_cancel(self, *_args):
        self._finish_drag_motion()
        if self.dragging:
            self.drag_end(None, 0, 0)

    def middle_click(self, _gesture, _count, _x, _y):
        self.dismiss_popovers()
        if self.kind == 'quota':
            send({'type': 'action', 'name': 'refresh_quota'})
        else:
            cfg = self.snap.get('overlayConfig') or {}
            send({'type': 'set_config', 'patch': {'ctxReadout': 'tokens' if cfg.get('ctxReadout', 'percent') == 'percent' else 'percent'}})

    def scroll(self, _controller, _dx, dy):
        if self.kind != 'quota' or not dy:
            return False
        send({'type': 'cycle_quota_pool', 'delta': -1 if dy < 0 else 1})
        return True

    def right_click(self, _gesture, _count, x, y):
        self.open_popover(x, y)

    def draw(self, _area, cr, width, height):
        scale = resolve_scale_factor(_area, cr)
        w, h = self.dimensions()
        w, h = max(int(width), w), max(int(height), h)
        surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, max(1, round(w * scale)), max(1, round(h * scale)))
        surface.set_device_scale(scale, scale)
        offscreen = cairo.Context(surface)
        ring, card = self.rectangles()
        context = self.snap.get('context') or {}
        quota = self.snap.get('quota') or {}
        selected = quota.get('selected') or {}
        if self.kind == 'ctx':
            percent = context.get('percent') if context.get('available') else None
            accent = (0.55, 0.89, 0.90)
            value = context.get('usedText') if (self.snap.get('overlayConfig') or {}).get('ctxReadout') == 'tokens' and context.get('available') else None
        else:
            percent = selected.get('percent')
            accent = (0.95, 0.55, 0.51) if quota.get('lowQuota') else (0.54, 0.71, 0.97)
            value = None
        draw_ring_badge(offscreen, ring[0] + 38, ring[1] + 38, percent, 'CTX' if self.kind == 'ctx' else 'Quota', accent, (0.27, 0.30, 0.36), value, shadow_preset(self.snap.get('overlayConfig')))
        if card:
            self.draw_card(offscreen, card)
        cr.set_source_surface(surface, 0, 0)
        cr.paint()

    def draw_card(self, cr, box):
        x, y, width, height = box
        labels = self.snap.get('labels') or {}
        context = self.snap.get('context') or {}
        quota = self.snap.get('quota') or {}
        draw_rounded_shadow(cr, x + 1, y + 1, width - 2, height - 2, 12, shadow_preset(self.snap.get('overlayConfig')))
        rounded(cr, x + 1, y + 1, width - 2, height - 2, 12)
        cr.set_source_rgb(0.09, 0.11, 0.15)
        cr.fill_preserve()
        cr.set_source_rgb(0.29, 0.32, 0.39)
        cr.set_line_width(1)
        cr.stroke()
        cr.set_source_rgb(0.95, 0.97, 0.99)
        text(cr, labels.get('ctxCardTitle', 'Context') if self.kind == 'ctx' else labels.get('quotaCardTitle', 'Quota'), x + 12, y + 8, width - 24, 13, weight=Pango.Weight.BOLD)
        if self.kind == 'ctx':
            if not context.get('available'):
                text(cr, labels.get('noData', 'No data'), x + 12, y + 36, width - 24, 11)
                return
            text(cr, self.snap.get('modelName') or context.get('modelName') or '', x + 12, y + 32, width - 24, 11)
            text(cr, f"{context.get('usedText', '?')} / {context.get('limitText', '?')}", x + 12, y + 55, width - 24, 11)
            percent = context.get('percent')
            self.progress(cr, x + 12, y + 78, width - 24, percent)
            if isinstance(percent, (int, float)):
                text(cr, f'{percent:.0f}%', x + width - 60, y + 86, 48, 9, True)
            if context.get('cacheHitPct') is not None:
                text(cr, f"{labels.get('cacheHit', 'Cache')}: {context['cacheHitPct']}%", x + 12, y + 96, width - 24, 10)
        else:
            pools = quota.get('pools') or []
            if not pools:
                text(cr, labels.get('noData', 'No data'), x + 12, y + 36, width - 24, 11)
            selected = (quota.get('selected') or {}).get('id')
            for i, pool in enumerate(pools):
                py = y + 34 + i * 42
                cr.set_source_rgb(*( (0.54, 0.71, 0.97) if pool.get('id') == selected else (0.9, 0.92, 0.95)))
                percent = pool.get('percent')
                label = f"{percent:.0f}%" if isinstance(percent, (int, float)) else '–'
                text(cr, f"{pool.get('id', '')}  {label}", x + 12, py, width - 24, 10)
                self.progress(cr, x + 12, py + 16, width - 24, percent)
                cr.set_source_rgb(0.7, 0.74, 0.8)
                text(cr, pool.get('countdown') or '', x + 12, py + 23, width - 24, 9)

    @staticmethod
    def progress(cr, x, y, width, percent):
        pct = max(0, min(100, percent)) if isinstance(percent, (int, float)) else 0
        cr.set_source_rgb(0.25, 0.28, 0.34)
        cr.rectangle(x, y, width, 4)
        cr.fill()
        cr.set_source_rgb(0.54, 0.71, 0.97)
        cr.rectangle(x, y, width * pct / 100, 4)
        cr.fill()


class Overlay(PopoverHost):
    def __init__(self):
        self.snap = {}
        self.boxes = {}
        self.cache = OrderedDict()
        self.image_dims = OrderedDict()
        self.hud_surface = None
        self.hud_key = None
        self.hud_boxes = {}
        self.region_key = None
        self.region_pending = False
        self.buffer = b''
        self.dragging = False
        self.grab_active = False
        self.pending_drag = None
        self.drag_tick_id = 0
        self.drag_start = (0, 0)
        self.drag_residual = (0.0, 0.0)
        self.current_margin = (0, 0)
        self.layout_key = None
        self.margin_key = None
        self.edge_docked = False
        self.rings_revealed = False
        self.edge_right_x = None
        self.popover = None
        self.tray = StatusNotifierTray(on_activate=lambda: send({'type': 'set_visibility', 'mode': 'toggle'}), on_command=send, on_secondary=lambda: send({'type': 'action', 'name': 'feed'}))
        self.window = Gtk.Window()
        Gtk4LayerShell.init_for_window(self.window)
        Gtk4LayerShell.set_namespace(self.window, 'gemini-chan-overlay')
        Gtk4LayerShell.set_keyboard_mode(self.window, Gtk4LayerShell.KeyboardMode.NONE)
        Gtk4LayerShell.set_exclusive_zone(self.window, 0)
        provider = Gtk.CssProvider()
        provider.load_from_data(b'window, drawingarea { background: transparent; box-shadow: none; }')
        display = Gdk.Display.get_default()
        if display is None:
            raise RuntimeError('Wayland display unavailable')
        Gtk.StyleContext.add_provider_for_display(display, provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        self.area = Gtk.DrawingArea()
        self.area.set_draw_func(self.draw)
        self.window.set_child(self.area)
        self.window.connect('realize', self.realized)
        self.window.connect('close-request', self.close)
        self._connect_popover_focus()
        self.ctx_window = RingWindow('ctx')
        self.quota_window = RingWindow('quota')
        for ring in (self.ctx_window, self.quota_window):
            ring.popover_peers = self._popover_peers
        drag = Gtk.GestureDrag.new()
        drag.set_button(1)
        drag.connect('drag-begin', self.drag_begin)
        drag.connect('drag-update', self.drag_update)
        drag.connect('drag-end', self.drag_end)
        drag.connect('cancel', self.drag_cancel)
        self.area.add_controller(drag)
        right = Gtk.GestureClick.new()
        right.set_button(3)
        right.connect('pressed', self.right_click)
        self.area.add_controller(right)
        middle = Gtk.GestureClick.new()
        middle.set_button(2)
        middle.connect('pressed', self.middle_click)
        self.area.add_controller(middle)
        scroll = Gtk.EventControllerScroll.new(Gtk.EventControllerScrollFlags.VERTICAL)
        scroll.connect('scroll', self.scroll)
        self.area.add_controller(scroll)
        os.set_blocking(sys.stdin.fileno(), False)
        self.input_channel = GLib.IOChannel.unix_new(sys.stdin.fileno())
        GLib.io_add_watch(self.input_channel, GLib.PRIORITY_DEFAULT, GLib.IOCondition(GLib.IO_IN | GLib.IO_HUP | GLib.IO_ERR), self.read_input)
        if GLibUnix is not None and hasattr(GLibUnix, 'signal_add'):
            for sig in (signal.SIGINT, signal.SIGTERM):
                GLibUnix.signal_add(GLib.PRIORITY_DEFAULT, sig, self.signal_quit)
        elif hasattr(GLib, 'unix_signal_add'):
            for sig in (signal.SIGINT, signal.SIGTERM):
                GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, sig, self.signal_quit)

    def _popover_peers(self) -> list[PopoverHost]:
        peers: list[PopoverHost] = [self]
        peers.extend(ring for ring in (getattr(self, 'ctx_window', None), getattr(self, 'quota_window', None)) if ring)
        return peers

    def close(self, *_args):
        tray = getattr(self, 'tray', None)
        if tray:
            tray.stop()
        send({'type': 'quit'})
        loop.quit()
        return False

    def signal_quit(self):
        self.close()
        return False

    def realized(self, *_args):
        self.region_key = None
        self.region_pending = False
        if not getattr(self, 'region_pending', False):
            self.region_pending = True
            GLib.idle_add(self.update_region)
        if not self.dragging:
            self.margin_key = None

    def apply_config(self):
        cfg = self.snap.get('overlayConfig', {})
        anchor = cfg.get('anchor', 'bottom-right')
        layer = cfg.get('layer', 'top')
        size = int(cfg.get('size', 220))
        layout = self.snap.get('poseLayout') or {}
        src_w = int(layout.get('srcWidth') or 392)
        src_h = int(layout.get('srcHeight') or 252)
        sprite_w, _ = sprite_dimensions(size, src_w, src_h)
        layout_key = (layer, anchor, size, sprite_w)
        if layout_key != self.layout_key:
            if self.layout_key is None or self.layout_key[2:] != (size, sprite_w):
                cache = getattr(self, 'cache', None)
                if cache is not None:
                    cache.clear()
                self.hud_surface = None
                self.hud_key = None
            Gtk4LayerShell.set_layer(self.window, Gtk4LayerShell.Layer.OVERLAY if layer == 'overlay' else Gtk4LayerShell.Layer.TOP)
            for edge, enabled in ((Gtk4LayerShell.Edge.TOP, anchor.startswith('top')), (Gtk4LayerShell.Edge.BOTTOM, anchor.startswith('bottom')), (Gtk4LayerShell.Edge.LEFT, anchor.endswith('left')), (Gtk4LayerShell.Edge.RIGHT, anchor.endswith('right'))):
                Gtk4LayerShell.set_anchor(self.window, edge, enabled)
            width = overlay_width(sprite_w)
            self.area.set_content_width(width)
            self.area.set_content_height(overlay_height(size))
            self.window.set_default_size(width, overlay_height(size))
            self.layout_key = layout_key
            layout_changed = True
        else:
            layout_changed = False
        margin_key = (int(cfg.get('marginX', 24)), int(cfg.get('marginY', 24)), anchor)
        if not self.dragging and (margin_key != self.margin_key or layout_changed):
            # Re-clamp on size/anchor changes so the bubble box never ends up off-screen.
            self.set_margins(margin_key[0], margin_key[1])
            self.margin_key = margin_key
        else:
            self._update_edge_docked()
        self.sync_rings()

    def sync_rings(self):
        cfg = self.snap.get('overlayConfig') or {}
        if not self.snap.get('characterVisible') or not has_click_rings(cfg):
            self.rings_revealed = False
        layout = self.snap.get('poseLayout') or {}
        size = int(cfg.get('size', 220))
        sprite_w, _ = sprite_dimensions(size, int(layout.get('srcWidth') or 392), int(layout.get('srcHeight') or 252))
        width = overlay_width(sprite_w)
        for ring in (getattr(self, 'ctx_window', None), getattr(self, 'quota_window', None)):
            if ring:
                ring.sync(self.snap, *self.current_margin, width, overlay_height(size), getattr(self, 'rings_revealed', False))

    def _layout_size(self):
        cfg = self.snap.get('overlayConfig') or {}
        layout = self.snap.get('poseLayout') or {}
        size = int(cfg.get('size', 220))
        sprite_w, _ = sprite_dimensions(size, int(layout.get('srcWidth') or 392), int(layout.get('srcHeight') or 252))
        return overlay_width(sprite_w), overlay_height(size)

    def _update_edge_docked(self):
        anchor = (self.snap.get('overlayConfig') or {}).get('anchor', 'bottom-right')
        width, _height = self._layout_size()
        docked, self.edge_right_x = right_edge_metrics(self.current_margin[0], anchor, width, monitor_geometry(self.window))
        if docked != getattr(self, 'edge_docked', False):
            self.edge_docked = docked
            send({'type': 'set_edge_docked', 'docked': docked})

    def set_margins(self, x, y):
        anchor = self.snap.get('overlayConfig', {}).get('anchor', 'bottom-right')
        width, height = self._layout_size()
        x, y = clamp_overlay_margins(x, y, anchor, width, height, monitor_geometry(self.window))
        Gtk4LayerShell.set_margin(self.window, Gtk4LayerShell.Edge.RIGHT if anchor.endswith('right') else Gtk4LayerShell.Edge.LEFT, x)
        Gtk4LayerShell.set_margin(self.window, Gtk4LayerShell.Edge.BOTTOM if anchor.startswith('bottom') else Gtk4LayerShell.Edge.TOP, y)
        self.current_margin = (x, y)
        self._update_edge_docked()
        return self.current_margin

    def read_input(self, _source, _condition):
        try:
            chunk = os.read(sys.stdin.fileno(), 65536)
        except BlockingIOError:
            return True
        if not chunk:
            tray = getattr(self, 'tray', None)
            if tray:
                tray.stop()
            loop.quit()
            return False
        self.buffer += chunk
        latest_snap = None
        while b'\n' in self.buffer:
            line, self.buffer = self.buffer.split(b'\n', 1)
            try:
                message = json.loads(line)
                if message.get('type') == 'snapshot':
                    for ring in (getattr(self, 'ctx_window', None), getattr(self, 'quota_window', None)):
                        if ring:
                            ring.observe_snapshot(message)
                    latest_snap = message
            except (ValueError, TypeError):
                continue
        if latest_snap is not None:
            self.snap = latest_snap
            tray = getattr(self, 'tray', None)
            if tray:
                tray.sync(build_tray_menu_spec(latest_snap), logo_path=latest_snap.get('logoPath'), tooltip=latest_snap.get('poseLabel') or '')
            self.apply_config()
            visible = bool(latest_snap.get('characterVisible')) and bool((latest_snap.get('overlayConfig') or {}).get('showCharacter', True))
            if self.window.get_visible() != visible:
                self.window.set_visible(visible)
                self.region_key = None
            self.area.queue_draw()
        return True

    def get_dimensions(self, path):
        dims_cache = getattr(self, 'image_dims', None)
        if dims_cache is None:
            dims_cache = OrderedDict()
            self.image_dims = dims_cache
        if path in dims_cache:
            dims_cache.move_to_end(path)
            return dims_cache[path]
        try:
            with open(path, 'rb') as fp:
                hdr = fp.read(24)
            if len(hdr) >= 24 and hdr[:8] == b'\x89PNG\r\n\x1a\n' and hdr[12:16] == b'IHDR':
                dims = struct.unpack('>II', hdr[16:24])
            else:
                surface = cairo.ImageSurface.create_from_png(path)
                dims = (surface.get_width(), surface.get_height())
        except (OSError, cairo.Error, struct.error):
            return None
        dims_cache[path] = dims
        if len(dims_cache) > MAX_CACHE * 2:
            dims_cache.popitem(last=False)
        return dims

    def image(self, path, draw_w=None, draw_h=None, scale_x=1.0, scale_y=1.0, orig_w=None, orig_h=None, device_scale=None):
        cache = getattr(self, 'cache', None)
        if cache is None:
            cache = OrderedDict()
            self.cache = cache
        if device_scale is not None:
            scale_x = scale_y = max(1.0, float(device_scale))
        key = path if draw_w is None or draw_h is None else (path, draw_w, draw_h, round(scale_x, 3), round(scale_y, 3))
        if key in cache:
            cache.move_to_end(key)
            return cache[key]
        try:
            orig = cairo.ImageSurface.create_from_png(path)
        except (OSError, cairo.Error):
            return None
        ow = orig_w or orig.get_width()
        oh = orig_h or orig.get_height()
        if orig_w is None or orig_h is None:
            dims_cache = getattr(self, 'image_dims', None)
            if dims_cache is None:
                dims_cache = OrderedDict()
                self.image_dims = dims_cache
            dims_cache[path] = (ow, oh)
        if draw_w is not None and draw_h is not None and ow > 0 and oh > 0:
            pw = max(1, round(draw_w * scale_x))
            ph = max(1, round(draw_h * scale_y))
            if pw != ow or ph != oh:
                scaled = cairo.ImageSurface(cairo.FORMAT_ARGB32, pw, ph)
                scr = cairo.Context(scaled)
                scr.scale(pw / ow, ph / oh)
                scr.set_source_surface(orig, 0, 0)
                scr.paint()
                surface = scaled
            else:
                surface = orig
            surface.set_device_scale(scale_x, scale_y)
        else:
            surface = orig
        cache[key] = surface
        if len(cache) > MAX_CACHE:
            cache.popitem(last=False)
        return surface

    def shadow_image(self, path, draw_w, draw_h, scale_x, scale_y, orig_w, orig_h, shadow_name, image=None):
        cache = getattr(self, 'cache', None)
        if cache is None:
            cache = OrderedDict()
            self.cache = cache
        key = ('shadow', path, draw_w, draw_h, round(scale_x, 3), round(scale_y, 3), shadow_name)
        if key in cache:
            cache.move_to_end(key)
            return cache[key]
        image = image or self.image(path, draw_w, draw_h, scale_x, scale_y, orig_w, orig_h)
        result = make_sprite_shadow(image, draw_w, draw_h, scale_x, scale_y, SHADOW_PRESETS.get(shadow_name))
        if result is None:
            return None
        cache[key] = result
        if len(cache) > MAX_CACHE:
            cache.popitem(last=False)
        return result

    def update_region(self):
        self.region_pending = False
        surface = self.window.get_surface()
        if surface is None:
            return False
        key = tuple(sorted(self.boxes.items()))
        if key != getattr(self, 'region_key', None):
            region = cairo.Region()
            for x, y, w, h in self.boxes.values():
                region.union(cairo.RectangleInt(int(x), int(y), max(1, int(w)), max(1, int(h))))
            surface.set_input_region(region)
            self.region_key = key
        return False

    def _render_hud(self, width, surface_h, size, scale_x, scale_y, show_bubble, bubble_text, bubble_style, toy_kind, shadow=None):
        hud = cairo.ImageSurface(cairo.FORMAT_ARGB32, max(1, round(width * scale_x)), max(1, round(surface_h * scale_y)))
        hud.set_device_scale(scale_x, scale_y)
        cr = cairo.Context(hud)
        boxes = {}
        if show_bubble and bubble_text:
            bx, by, bw, bh = bubble_rect(width)
            draw_rounded_shadow(cr, bx, by, bw, bh, 12, shadow)
            rounded(cr, bx, by, bw, bh, 12)
            fill = cairo.LinearGradient(0, by, 0, by + bh)
            fill.add_color_stop_rgb(0, 36 / 255, 45 / 255, 61 / 255)
            fill.add_color_stop_rgb(1, 23 / 255, 28 / 255, 39 / 255)
            cr.set_source(fill)
            cr.fill_preserve()
            border = cairo.LinearGradient(bx, by, bx + bw, by + bh)
            for stop, color in enumerate(((103, 152, 238), (157, 155, 234), (215, 153, 200), (223, 182, 110), (121, 189, 164))):
                border.add_color_stop_rgb(stop / 4, *(component / 255 for component in color))
            cr.set_source(border)
            cr.set_line_width(2)
            cr.stroke()
            cr.set_source_rgb(23 / 255, 28 / 255, 39 / 255)
            if bubble_style == 'thought':
                for offset, radius in ((3, 2.5), (8, 1.5)):
                    cr.new_path()
                    cr.arc(width / 2, by + bh + offset, radius, 0, 2 * math.pi)
                    cr.fill()
            else:
                cr.move_to(width / 2 - 7, by + bh)
                cr.line_to(width / 2, by + bh + 7)
                cr.line_to(width / 2 + 7, by + bh)
                cr.close_path()
                cr.fill()
            if bubble_style == 'love':
                cr.set_source_rgb(214 / 255, 155 / 255, 184 / 255)
                text(cr, '♡', bx + bw - 27, by + 3, 20, 14, weight=Pango.Weight.BOLD)
            cr.set_source_rgb(241 / 255, 245 / 255, 249 / 255)
            text(cr, bubble_text, bx + 10, by + 6, bw - (34 if bubble_style == 'love' else 20), 14.5, lines=3, weight=Pango.Weight.SEMIBOLD)
            boxes['bubble'] = (bx, by, bw, bh + 10)
        if toy_kind:
            pill_w = 92
            px, py = (width - pill_w) // 2, SPRITE_TOP + size + 2
            draw_rounded_shadow(cr, px, py, pill_w, 16, 8, shadow)
            rounded(cr, px, py, pill_w, 16, 8)
            cr.set_source_rgba(0.12, 0.15, 0.2, 0.94)
            cr.fill()
            cr.set_source_rgb(0.86, 0.9, 0.95)
            text(cr, str(toy_kind), px + 4, py + 1, pill_w - 8, 10, True)
            boxes['toy'] = (px, py, pill_w, 16)
        return hud, boxes

    def draw(self, _area, cr, width, height):
        cfg = self.snap.get('overlayConfig', {})
        size = int(cfg.get('size', 220))
        scale_x = scale_y = resolve_scale_factor(_area, cr)

        bubble = self.snap.get('bubble') or {}
        show_char = bool(cfg.get('showCharacter', True))
        show_bubble = bool(cfg.get('showBubble', True) and show_char and bubble and bubble.get('text'))
        bubble_text = str(bubble.get('text') or '') if show_bubble else ''
        bubble_style = str(bubble.get('style') or '') if show_bubble else ''

        toy_kind = (self.snap.get('toy') or {}).get('kind') if show_char else None
        surface_h = max(int(height), overlay_height(size))
        shadow_name = cfg.get('shadow', 'medium')
        preset = shadow_preset(cfg)
        hud_key = (width, surface_h, size, scale_x, scale_y, show_bubble, bubble_text, bubble_style, toy_kind, shadow_name)
        if getattr(self, 'hud_surface', None) is None or hud_key != getattr(self, 'hud_key', None):
            hud_surface, hud_boxes = self._render_hud(width, surface_h, size, scale_x, scale_y, show_bubble, bubble_text, bubble_style, toy_kind, preset)
            self.hud_surface = hud_surface
            self.hud_boxes = hud_boxes
            self.hud_key = hud_key

        self.boxes = dict(self.hud_boxes)
        cr.set_source_surface(self.hud_surface, 0, 0)
        cr.paint()

        if show_char and self.snap.get('framePath'):
            frame_path = self.snap['framePath']
            dims = self.get_dimensions(frame_path)
            if dims:
                orig_w, orig_h = dims
                draw_w, draw_h = sprite_dimensions(size, orig_w, orig_h, max_width=width)
                image = self.image(frame_path, draw_w, draw_h, scale_x, scale_y, orig_w, orig_h)
                if image:
                    layout = self.snap.get('poseLayout') or {}
                    ratio = max(0, min(0.95, float(layout.get('clipRightRatio', 0))))
                    visible_width = draw_w * (1 - ratio)
                    x = (width - draw_w) // 2
                    sy = SPRITE_TOP + (size - draw_h) // 2
                    sx = x + draw_w - visible_width if layout.get('align') == 'right' else x
                    edge_x = getattr(self, 'edge_right_x', None)
                    if layout.get('align') == 'right' and getattr(self, 'edge_docked', False) and edge_x is not None:
                        # Docked at the desktop's right edge: the clipped edge sits exactly on the desktop edge.
                        sx = edge_x - visible_width
                    if preset:
                        shadow = self.shadow_image(frame_path, draw_w, draw_h, scale_x, scale_y, orig_w, orig_h, shadow_name, image)
                        if shadow:
                            shadow_surface, pad = shadow
                            cr.save()
                            cr.rectangle(sx - pad, sy - pad, visible_width + pad + (0 if ratio > 0 else pad), draw_h + 2 * pad + preset['offset_y'])
                            cr.clip()
                            cr.set_source_surface(shadow_surface, sx - pad, sy - pad + preset['offset_y'])
                            cr.paint()
                            cr.restore()
                    cr.save()
                    cr.rectangle(sx, sy, visible_width, draw_h)
                    cr.clip()
                    cr.set_source_surface(image, sx, sy)
                    cr.paint()
                    cr.restore()
                    self.boxes['sprite'] = (int(sx), int(sy), int(visible_width), int(draw_h))

        region_target = tuple(sorted(self.boxes.items()))
        if region_target != getattr(self, 'region_key', None) and not getattr(self, 'region_pending', False):
            self.region_pending = True
            GLib.idle_add(self.update_region)

    def hit(self, key, x, y):
        box = self.boxes.get(key)
        return box is not None and box[0] <= x < box[0] + box[2] and box[1] <= y < box[1] + box[3]

    def _apply_drag_delta(self, dx, dy):
        anchor = self.snap.get('overlayConfig', {}).get('anchor', 'bottom-right')
        self.drag_residual = apply_clamped_drag_delta(
            self.current_margin,
            getattr(self, 'drag_residual', (0.0, 0.0)),
            dx,
            dy,
            anchor,
            self.set_margins,
        )
        self.sync_rings()

    def _flush_drag(self, _widget, _clock):
        self.drag_tick_id = 0
        pending = getattr(self, 'pending_drag', None)
        self.pending_drag = None
        if self.dragging and pending is not None:
            self._apply_drag_delta(*pending)
        return GLib.SOURCE_REMOVE

    def _cancel_drag_tick(self):
        tick_id = getattr(self, 'drag_tick_id', 0)
        if tick_id:
            remove_cb = getattr(self.area, 'remove_tick_callback', None)
            if callable(remove_cb):
                remove_cb(tick_id)
            self.drag_tick_id = 0

    def drag_begin(self, _gesture, x, y):
        self._begin_pointer_press()
        self.drag_start = (x, y)
        self.dragging = False
        self.grab_active = False
        self.pending_drag = None
        self.drag_residual = (0.0, 0.0)

    def drag_update(self, _gesture, dx, dy):
        if not self.dragging:
            if math.hypot(dx, dy) <= 5:
                return
            self.dragging = True
            self.grab_active = True
            send({'type': 'grab_start'})
        get_frame_clock = getattr(self.area, 'get_frame_clock', None)
        clock = get_frame_clock() if callable(get_frame_clock) else None
        if isinstance(clock, Gdk.FrameClock):
            self.pending_drag = (dx, dy)
            if not getattr(self, 'drag_tick_id', 0):
                self.drag_tick_id = self.area.add_tick_callback(self._flush_drag)
        else:
            self._apply_drag_delta(dx, dy)

    def drag_end(self, _gesture, _dx, _dy):
        self._cancel_drag_tick()
        pending = getattr(self, 'pending_drag', None)
        self.pending_drag = None
        if self.dragging:
            if pending is not None:
                self._apply_drag_delta(*pending)
            # Ignore snapshots carrying the pre-drag margins until the bridge acknowledges the new ones.
            cfg = self.snap.get('overlayConfig', {})
            self.margin_key = (int(cfg.get('marginX', 24)), int(cfg.get('marginY', 24)), cfg.get('anchor', 'bottom-right'))
            self.dragging = False
            self._suppress_tap = False
            if getattr(self, 'grab_active', False):
                self.grab_active = False
                send({'type': 'grab_end'})
            send({'type': 'set_config', 'patch': {'marginX': self.current_margin[0], 'marginY': self.current_margin[1]}})
        elif self._suppress_tap:
            self._suppress_tap = False
        elif self.hit('bubble', *self.drag_start):
            send({'type': 'pop_bubble'})
        elif self.hit('toy', *self.drag_start):
            send({'type': 'action', 'name': 'play_toy'})
        elif self.hit('sprite', *self.drag_start):
            if has_click_rings(self.snap.get('overlayConfig') or {}):
                self.rings_revealed = not getattr(self, 'rings_revealed', False)
                self.sync_rings()
            send({'type': 'action', 'name': 'pet'})

    def middle_click(self, _gesture, _count, x, y):
        self.dismiss_popovers()
        if self.hit('bubble', x, y):
            cfg = self.snap.get('overlayConfig') or {}
            send({'type': 'set_config', 'patch': {'showBubble': not cfg.get('showBubble', True)}})
        elif self.hit('sprite', x, y):
            send({'type': 'action', 'name': 'feed'})

    def scroll(self, controller, _dx, dy):
        if not dy:
            return False
        event = controller.get_current_event()
        position = event.get_position() if event else None
        if not position or not position[0]:
            return False
        x, y = position[1:3]
        if self.hit('sprite', x, y):
            size = self.snap.get('overlayConfig', {}).get('size', 220)
            size = max(120, min(480, size + (20 if dy < 0 else -20)))
            send({'type': 'set_config', 'patch': {'size': size}})
            return True
        return False

    def drag_cancel(self, *_args):
        self._cancel_drag_tick()
        self.pending_drag = None
        if self.dragging or getattr(self, 'grab_active', False):
            cfg = self.snap.get('overlayConfig', {})
            self.margin_key = (int(cfg.get('marginX', 24)), int(cfg.get('marginY', 24)), cfg.get('anchor', 'bottom-right'))
            self.dragging = False
            self.grab_active = False
            send({'type': 'grab_end'})
            send({'type': 'set_config', 'patch': {'marginX': self.current_margin[0], 'marginY': self.current_margin[1]}})

    def right_click(self, _gesture, _count, x, y):
        self.open_popover(x, y)


if __name__ == '__main__':
    Gtk.init()
    loop = GLib.MainLoop()
    overlay = Overlay()
    loop.run()
