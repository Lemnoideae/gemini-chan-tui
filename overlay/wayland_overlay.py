#!/usr/bin/env python3
import importlib
import json
import math
import os
import signal
import struct
import sys
from collections import OrderedDict
from ctypes import CDLL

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
                                  title=label(f'{key}.{value}') if key == 'anchor' else str(value)) for value in values])

    visible = snap.get('characterVisible', True)
    widgets = [item(key, 'check', patch(field, not cfg.get(field, True)), cfg.get(field, True))
               for key, field in (('character', 'showCharacter'), ('bubble', 'showBubble'), ('ctx', 'showCtx'), ('quota', 'showQuota'))]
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
    languages = [item('language.' + lang, 'radio', {'type': 'set_language', 'language': lang}, config.get('language', 'ko') == lang, title=title) for lang, title in (('ko', '한국어'), ('en', 'English'), ('ja', '日本語'), ('zh', '中文'))]
    return [item('visibility', command={'type': 'set_visibility', 'mode': 'toggle'}, title=label('hide' if visible else 'show')),
            item('alwaysShow', 'check', {'type': 'set_always_show', 'enabled': not cfg.get('alwaysShow', False)}, cfg.get('alwaysShow', False)),
            submenu('widgets', widgets), item('separator.1', 'separator'),
            item('auto', 'check', {'type': 'action', 'name': 'auto'}, config.get('autoMode', True)),
            submenu('poses', poses), submenu('actions', actions), submenu('toy', toys), item('separator.2', 'separator'),
            submenu('quotaPool', pools),
            submenu('ctxReadout', [item(value, 'radio', patch('ctxReadout', value), cfg.get('ctxReadout', 'percent') == value) for value in ('percent', 'tokens')]),
            choices('size', (160, 220, 280, 360), cfg.get('size', 220), 'size'),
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
            for child in entry.get('children', []):
                flat.append(child)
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


class PopoverHost:
    """Context-menu lifecycle shared by the character overlay and both ring windows."""
    popover = None
    _popover_saw_active = False
    _suppress_tap = False

    def _popover_peers(self):
        peers = getattr(self, 'popover_peers', None)
        found = peers() if callable(peers) else None
        return found or [self]

    def _popover_open(self):
        popover = self.popover
        return popover is not None and bool(popover.get_visible())

    def _popdown_own(self):
        if self._popover_open():
            self.popover.popdown()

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


def draw_ring_badge(cr, cx, cy, percent, title, accent_color, track_color, value_text=None):
    cr.save()
    cr.new_path()
    cr.arc(cx, cy + 2, 33, 0, 2 * math.pi)
    cr.set_source_rgba(0, 0, 0, 0.3)
    cr.fill()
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
        self.popover_peers = None
        self.pending_drag = None
        self.drag_tick_id = 0
        self.draw_key = None
        self.drag_origin = (0, 0)
        self.window = Gtk.Window()
        Gtk4LayerShell.init_for_window(self.window)
        Gtk4LayerShell.set_namespace(self.window, 'gemini-chan-overlay-' + kind)
        Gtk4LayerShell.set_keyboard_mode(self.window, Gtk4LayerShell.KeyboardMode.NONE)
        Gtk4LayerShell.set_exclusive_zone(self.window, 0)
        self.area = Gtk.DrawingArea()
        self.area.set_draw_func(self.draw)
        self.window.set_child(self.area)
        self.window.connect('realize', self.update_region)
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
            return 76, 76
        pools = (self.snap.get('quota') or {}).get('pools') or []
        card_h = 150 if self.kind == 'ctx' else max(100, 52 + len(pools) * 42)
        return 232, 76 + 8 + card_h

    def rectangles(self):
        width, height = self.dimensions()
        anchor = (self.snap.get('overlayConfig') or {}).get('anchor', 'bottom-right')
        x = width - 76 if anchor.endswith('right') else 0
        y = height - 76 if anchor.startswith('bottom') else 0
        ring = (x, y, 76, 76)
        card = None
        if self.card_open:
            card_h = height - 84
            card = (0, 0 if anchor.startswith('bottom') else 84, width, card_h)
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
            return (self.card_open, anchor, cfg.get('ctxReadout', 'percent'), context.get('available'), context.get('percent'), context.get('usedText'), context.get('limitText'), context.get('cacheHitPct'), snap.get('modelName'), context.get('modelName'), labels.get('ctxCardTitle'), labels.get('noData'), labels.get('cacheHit'))
        quota = snap.get('quota') or {}
        selected = quota.get('selected') or {}
        return (self.card_open, anchor, quota.get('lowQuota'), selected.get('id'), selected.get('percent'), tuple((pool.get('id'), pool.get('percent'), pool.get('countdown')) for pool in (quota.get('pools') or [])), labels.get('quotaCardTitle'), labels.get('noData'))

    def set_margins(self, x, y):
        anchor = (self.snap.get('overlayConfig') or {}).get('anchor', 'bottom-right')
        x, y = max(0, round(x)), max(0, round(y))
        if (anchor, x, y) != self.margin_layout:
            Gtk4LayerShell.set_margin(self.window, Gtk4LayerShell.Edge.RIGHT if anchor.endswith('right') else Gtk4LayerShell.Edge.LEFT, x)
            Gtk4LayerShell.set_margin(self.window, Gtk4LayerShell.Edge.BOTTOM if anchor.startswith('bottom') else Gtk4LayerShell.Edge.TOP, y)
            self.margin_layout = (anchor, x, y)
        self.current_margin = (x, y)

    def observe_snapshot(self, snap):
        if self.pending_position is not None and (snap.get('overlayConfig') or {}).get(self.pos_field) == self.pending_position:
            self.pending_position = None

    def sync(self, snap, char_x, char_y, char_w, char_h):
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
        visible = bool(snap.get('characterVisible')) and bool(cfg.get('showCtx' if self.kind == 'ctx' else 'showQuota', True))
        if self.window.get_visible() != visible:
            self.window.set_visible(visible)

    def _apply_drag_delta(self, dx, dy):
        anchor = (self.snap.get('overlayConfig') or {}).get('anchor', 'bottom-right')
        nx = max(0, round(self.current_margin[0] + (-dx if anchor.endswith('right') else dx)))
        ny = max(0, round(self.current_margin[1] + (-dy if anchor.startswith('bottom') else dy)))
        self.set_margins(nx, ny)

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
        draw_ring_badge(offscreen, ring[0] + 38, ring[1] + 38, percent, 'CTX' if self.kind == 'ctx' else 'Quota', accent, (0.27, 0.30, 0.36), value)
        if card:
            self.draw_card(offscreen, card)
        cr.set_source_surface(surface, 0, 0)
        cr.paint()

    def draw_card(self, cr, box):
        x, y, width, height = box
        labels = self.snap.get('labels') or {}
        context = self.snap.get('context') or {}
        quota = self.snap.get('quota') or {}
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
        self.current_margin = (0, 0)
        self.layout_key = None
        self.margin_key = None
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

    def _popover_peers(self):
        return [self] + [ring for ring in (getattr(self, 'ctx_window', None), getattr(self, 'quota_window', None)) if ring]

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
            width = max(260, sprite_w + 24)
            self.area.set_content_width(width)
            self.area.set_content_height(size + 96)
            self.window.set_default_size(width, size + 96)
            self.layout_key = layout_key
        margin_key = (int(cfg.get('marginX', 24)), int(cfg.get('marginY', 24)), anchor)
        if not self.dragging and margin_key != self.margin_key:
            self.set_margins(margin_key[0], margin_key[1])
            self.margin_key = margin_key
        self.sync_rings()

    def sync_rings(self):
        cfg = self.snap.get('overlayConfig') or {}
        layout = self.snap.get('poseLayout') or {}
        size = int(cfg.get('size', 220))
        sprite_w, _ = sprite_dimensions(size, int(layout.get('srcWidth') or 392), int(layout.get('srcHeight') or 252))
        width = max(260, sprite_w + 24)
        for ring in (getattr(self, 'ctx_window', None), getattr(self, 'quota_window', None)):
            if ring:
                ring.sync(self.snap, *self.current_margin, width, size + 96)

    def set_margins(self, x, y):
        anchor = self.snap.get('overlayConfig', {}).get('anchor', 'bottom-right')
        Gtk4LayerShell.set_margin(self.window, Gtk4LayerShell.Edge.RIGHT if anchor.endswith('right') else Gtk4LayerShell.Edge.LEFT, max(0, x))
        Gtk4LayerShell.set_margin(self.window, Gtk4LayerShell.Edge.BOTTOM if anchor.startswith('bottom') else Gtk4LayerShell.Edge.TOP, max(0, y))
        self.current_margin = (max(0, x), max(0, y))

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

    def _render_hud(self, width, surface_h, size, scale_x, scale_y, show_bubble, bubble_text, bubble_style, toy_kind):
        hud = cairo.ImageSurface(cairo.FORMAT_ARGB32, max(1, round(width * scale_x)), max(1, round(surface_h * scale_y)))
        hud.set_device_scale(scale_x, scale_y)
        cr = cairo.Context(hud)
        boxes = {}
        if show_bubble and bubble_text:
            bw = min(width - 16, 268)
            bx = (width - bw) // 2
            by, bh = 4, 66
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
            px, py = (width - pill_w) // 2, size + 80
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
        surface_h = max(int(height), size + 96)
        hud_key = (width, surface_h, size, scale_x, scale_y, show_bubble, bubble_text, bubble_style, toy_kind)
        if getattr(self, 'hud_surface', None) is None or hud_key != getattr(self, 'hud_key', None):
            hud_surface, hud_boxes = self._render_hud(width, surface_h, size, scale_x, scale_y, show_bubble, bubble_text, bubble_style, toy_kind)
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
                    sy = 78 + (size - draw_h) // 2
                    sx = x + draw_w - visible_width if layout.get('align') == 'right' else x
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
        nx = max(0, round(self.current_margin[0] + (-dx if anchor.endswith('right') else dx)))
        ny = max(0, round(self.current_margin[1] + (-dy if anchor.startswith('bottom') else dy)))
        self.set_margins(nx, ny)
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
