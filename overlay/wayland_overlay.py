#!/usr/bin/env python3
from ctypes import CDLL
CDLL('libgtk4-layer-shell.so.0')
import gi
gi.require_version('Gtk', '4.0')
gi.require_version('Gtk4LayerShell', '1.0')
from gi.repository import Gtk, Gdk, GLib, Pango, PangoCairo, Gtk4LayerShell, Gio
gi.require_foreign('cairo')
import cairo
import json
import math
import os
import signal
import sys
from collections import OrderedDict


def send(value):
    try:
        sys.stdout.write(json.dumps(value, ensure_ascii=False) + '\n')
        sys.stdout.flush()
    except (BrokenPipeError, OSError):
        loop.quit()


def rounded(cr, x, y, w, h, r):
    r = min(r, w / 2, h / 2)
    cr.new_sub_path()
    for cx, cy, angle in ((x+w-r, y+r, -90), (x+w-r, y+h-r, 0), (x+r, y+h-r, 90), (x+r, y+r, 180)):
        cr.arc(cx, cy, r, math.radians(angle), math.radians(angle+90))
    cr.close_path()


def text(cr, value, x, y, width, size=10, center=False, lines=1):
    layout = PangoCairo.create_layout(cr)
    layout.set_text(str(value or ''), -1)
    layout.set_width(int(width * Pango.SCALE))
    layout.set_wrap(Pango.WrapMode.WORD_CHAR)
    layout.set_ellipsize(Pango.EllipsizeMode.END)
    layout.set_height(-lines)
    layout.set_alignment(Pango.Alignment.CENTER if center else Pango.Alignment.LEFT)
    desc = Pango.FontDescription('Sans')
    desc.set_absolute_size(size * Pango.SCALE)
    layout.set_font_description(desc)
    cr.move_to(x, y)
    PangoCairo.show_layout(cr, layout)


class Overlay:
    def __init__(self):
        self.snap = {}
        self.boxes = {}
        self.cache = OrderedDict()
        self.region_key = None
        self.buffer = b''
        self.dragging = False
        self.drag_start = (0, 0)
        self.drag_margin = (0, 0)
        self.current_margin = (0, 0)
        self.layout_key = None
        self.margin_key = None
        self.popover = None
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
        drag = Gtk.GestureDrag.new()
        drag.set_button(1)
        drag.connect('drag-begin', self.drag_begin)
        drag.connect('drag-update', self.drag_update)
        drag.connect('drag-end', self.drag_end)
        self.area.add_controller(drag)
        right = Gtk.GestureClick.new()
        right.set_button(3)
        right.connect('pressed', self.right_click)
        self.area.add_controller(right)
        os.set_blocking(sys.stdin.fileno(), False)
        self.input_channel = GLib.IOChannel.unix_new(sys.stdin.fileno())
        GLib.io_add_watch(self.input_channel, GLib.PRIORITY_DEFAULT, GLib.IOCondition(GLib.IO_IN | GLib.IO_HUP | GLib.IO_ERR), self.read_input)
        if hasattr(GLib, 'unix_signal_add'):
            for sig in (signal.SIGINT, signal.SIGTERM):
                GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, sig, self.signal_quit)

    def close(self, *_args):
        send({'type': 'quit'})
        loop.quit()
        return False

    def signal_quit(self):
        self.close()
        return False

    def realized(self, *_args):
        self.region_key = None
        GLib.idle_add(self.update_region)

    def apply_config(self):
        cfg = self.snap.get('overlayConfig', {})
        anchor = cfg.get('anchor', 'bottom-right')
        layer = cfg.get('layer', 'top')
        size = int(cfg.get('size', 220))
        layout_key = (layer, anchor, size)
        if layout_key != self.layout_key:
            Gtk4LayerShell.set_layer(self.window, Gtk4LayerShell.Layer.OVERLAY if layer == 'overlay' else Gtk4LayerShell.Layer.TOP)
            for edge, enabled in ((Gtk4LayerShell.Edge.TOP, anchor.startswith('top')), (Gtk4LayerShell.Edge.BOTTOM, anchor.startswith('bottom')), (Gtk4LayerShell.Edge.LEFT, anchor.endswith('left')), (Gtk4LayerShell.Edge.RIGHT, anchor.endswith('right'))):
                Gtk4LayerShell.set_anchor(self.window, edge, enabled)
            width = max(260, size + 24)
            self.area.set_content_width(width)
            self.area.set_content_height(size + 170)
            self.window.set_default_size(width, size + 170)
            self.layout_key = layout_key
        margin_key = (int(cfg.get('marginX', 24)), int(cfg.get('marginY', 24)), anchor)
        if not self.dragging and margin_key != self.margin_key:
            self.set_margins(margin_key[0], margin_key[1])
            self.margin_key = margin_key

    def set_margins(self, x, y):
        anchor = self.snap.get('overlayConfig', {}).get('anchor', 'bottom-right')
        Gtk4LayerShell.set_margin(self.window, Gtk4LayerShell.Edge.RIGHT if anchor.endswith('right') else Gtk4LayerShell.Edge.LEFT, max(0, x))
        Gtk4LayerShell.set_margin(self.window, Gtk4LayerShell.Edge.BOTTOM if anchor.startswith('bottom') else Gtk4LayerShell.Edge.TOP, max(0, y))
        self.current_margin = (max(0, x), max(0, y))

    def read_input(self, _source, condition):
        try:
            chunk = os.read(sys.stdin.fileno(), 65536)
        except BlockingIOError:
            return True
        if not chunk:
            loop.quit()
            return False
        self.buffer += chunk
        while b'\n' in self.buffer:
            line, self.buffer = self.buffer.split(b'\n', 1)
            try:
                message = json.loads(line)
                if message.get('type') == 'snapshot':
                    self.snap = message
                    self.apply_config()
                    visible = bool(message.get('characterVisible'))
                    if self.window.get_visible() != visible:
                        self.window.set_visible(visible)
                        self.region_key = None
                    self.area.queue_draw()
            except (ValueError, TypeError):
                continue
        return True

    def image(self, path):
        if path in self.cache:
            self.cache.move_to_end(path)
            return self.cache[path]
        try:
            surface = cairo.ImageSurface.create_from_png(path)
        except (OSError, cairo.Error):
            return None
        self.cache[path] = surface
        if len(self.cache) > 96:
            self.cache.popitem(last=False)
        return surface

    def update_region(self):
        surface = self.window.get_surface()
        if surface is None:
            return False
        key = tuple(sorted(self.boxes.items()))
        if key != self.region_key:
            region = cairo.Region()
            for x, y, w, h in self.boxes.values():
                region.union(cairo.RectangleInt(int(x), int(y), max(1, int(w)), max(1, int(h))))
            surface.set_input_region(region)
            self.region_key = key
        return False

    def draw(self, _area, cr, width, _height):
        cfg = self.snap.get('overlayConfig', {})
        size = int(cfg.get('size', 220))
        x = (width - size) // 2
        self.boxes = {}
        bubble = self.snap.get('bubble')
        if cfg.get('showBubble', True) and cfg.get('showCharacter', True) and bubble and bubble.get('text'):
            bx, by, bw, bh = 8, 4, width-16, 62
            rounded(cr, bx, by, bw, bh, 12)
            cr.set_source_rgba(0.08, 0.08, 0.15, 0.91)
            cr.fill_preserve()
            cr.set_source_rgba(*( (0.98, 0.56, 0.63, 0.95) if bubble.get('style') == 'love' else (0.55, 0.65, 1, 0.95) ))
            cr.set_line_width(2)
            cr.stroke()
            cr.move_to(width/2-7, by+bh)
            cr.line_to(width/2, by+bh+7)
            cr.line_to(width/2+7, by+bh)
            cr.close_path()
            cr.fill()
            cr.set_source_rgb(1, 1, 1)
            text(cr, bubble['text'], bx+10, by+8, bw-20, 12, lines=3)
            self.boxes['bubble'] = (bx, by, bw, bh+7)
        if cfg.get('showCharacter', True) and self.snap.get('framePath'):
            image = self.image(self.snap['framePath'])
            if image:
                layout = self.snap.get('poseLayout') or {}
                ratio = max(0, min(0.95, float(layout.get('clipRightRatio', 0))))
                visible_width = size * (1-ratio)
                sx = x + size-visible_width if layout.get('align') == 'right' else x
                cr.save()
                cr.rectangle(sx, 78, visible_width, size)
                cr.clip()
                cr.translate(sx, 78)
                cr.scale(size/image.get_width(), size/image.get_height())
                cr.set_source_surface(image, 0, 0)
                cr.paint()
                cr.restore()
                self.boxes['sprite'] = (int(sx), 78, int(visible_width), size)
        ring_y = size + 91
        if cfg.get('showCtx', True):
            context = self.snap.get('context') or {}
            self.ring(cr, width//2-69, ring_y, context.get('percent') if context.get('available') else None, 'CTX', f"{context.get('usedText', '?')}/{context.get('limitText', '?')}", self.snap.get('modelName', ''))
            self.boxes['ctx_ring'] = (width//2-104, ring_y-3, 70, 78)
        if cfg.get('showQuota', True):
            quota = (self.snap.get('quota') or {}).get('selected') or {}
            self.ring(cr, width//2+69, ring_y, quota.get('percent'), 'Quota', quota.get('id', ''), quota.get('countdown', ''))
            self.boxes['quota_ring'] = (width//2+34, ring_y-3, 70, 78)
        GLib.idle_add(self.update_region)

    def ring(self, cr, cx, y, percent, title, detail, extra):
        cy = y+24
        cr.set_line_width(5)
        cr.set_source_rgba(0.2, 0.2, 0.27, 0.85)
        cr.arc(cx, cy, 22, 0, 2*math.pi)
        cr.stroke()
        if isinstance(percent, (int, float)):
            pct = max(0, min(100, percent))
            color = (0.25, 0.83, 0.7) if pct >= 50 else (0.98, 0.72, 0.3) if pct >= 20 else (0.98, 0.4, 0.38)
            cr.set_source_rgb(*color)
            cr.arc(cx, cy, 22, -math.pi/2, -math.pi/2 + 2*math.pi*pct/100)
            cr.stroke()
            label = f'{pct:.0f}%'
        else:
            label = '–'
        cr.set_source_rgb(1, 1, 1)
        text(cr, label, cx-22, cy-7, 44, 11, True)
        text(cr, title, cx-50, y-11, 100, 9, True)
        text(cr, detail, cx-65, y+49, 130, 9, True)
        text(cr, extra, cx-65, y+61, 130, 8, True)

    def hit(self, key, x, y):
        box = self.boxes.get(key)
        return box is not None and box[0] <= x < box[0]+box[2] and box[1] <= y < box[1]+box[3]

    def drag_begin(self, _gesture, x, y):
        self.drag_start = (x, y)
        self.drag_margin = self.current_margin
        self.dragging = False

    def drag_update(self, _gesture, dx, dy):
        if math.hypot(dx, dy) <= 5 and not self.dragging:
            return
        self.dragging = True
        anchor = self.snap.get('overlayConfig', {}).get('anchor', 'bottom-right')
        x = self.drag_margin[0] + (-dx if anchor.endswith('right') else dx)
        y = self.drag_margin[1] + (-dy if anchor.startswith('bottom') else dy)
        self.set_margins(round(x), round(y))

    def drag_end(self, _gesture, _dx, _dy):
        if self.dragging:
            # Ignore snapshots carrying the pre-drag margins until the bridge acknowledges the new ones.
            cfg = self.snap.get('overlayConfig', {})
            self.margin_key = (int(cfg.get('marginX', 24)), int(cfg.get('marginY', 24)), cfg.get('anchor', 'bottom-right'))
            self.dragging = False
            send({'type': 'set_config', 'patch': {'marginX': self.current_margin[0], 'marginY': self.current_margin[1]}})
        elif self.hit('quota_ring', *self.drag_start):
            send({'type': 'action', 'name': 'cycle_quota_pool'})
        elif self.hit('sprite', *self.drag_start):
            send({'type': 'action', 'name': 'poke' if self.snap.get('isAgentWorking') else 'pet'})

    def right_click(self, _gesture, _count, x, y):
        if self.popover:
            self.popover.unparent()
        labels = self.snap.get('labels') or {}
        cfg = self.snap.get('overlayConfig') or {}
        group = Gio.SimpleActionGroup()
        menu = Gio.Menu()
        def add(model, key, callback, suffix=''):
            name = f'a{len(group.list_actions())}'
            action = Gio.SimpleAction.new(name, None)
            action.connect('activate', lambda _a, _p: callback())
            group.add_action(action)
            model.append(labels.get(key, key) + suffix, 'overlay.' + name)
        for key, field in (('bubble','showBubble'),('ctx','showCtx'),('quota','showQuota')):
            add(menu, key, lambda field=field: send({'type':'set_config','patch':{field:not cfg.get(field, True)}}), ' ✓' if cfg.get(field, True) else '')
        layers = Gio.Menu()
        for layer in ('top','overlay'):
            add(layers, layer, lambda layer=layer: send({'type':'set_config','patch':{'layer':layer}}))
        menu.append_submenu(labels.get('layer','Layer'), layers)
        sizes = Gio.Menu()
        for size in (160,220,280,340):
            add(sizes, str(size), lambda size=size: send({'type':'set_config','patch':{'size':size}}))
        menu.append_submenu(labels.get('size','Size'), sizes)
        for key, action in (('pet','pet'),('poke','poke'),('feed','feed'),('auto','auto'),('next','pin_next')):
            add(menu, key, lambda action=action: send({'type':'action','name':action}))
        add(menu, 'hide', lambda: send({'type':'set_visibility','mode':'hide'}))
        add(menu, 'quit', lambda: send({'type':'quit'}))
        self.area.insert_action_group('overlay', group)
        self.popover = Gtk.PopoverMenu.new_from_model(menu)
        self.popover.set_parent(self.area)
        rect = Gdk.Rectangle()
        rect.x = int(x)
        rect.y = int(y)
        rect.width = 1
        rect.height = 1
        self.popover.set_pointing_to(rect)
        self.popover.popup()


if __name__ == '__main__':
    Gtk.init()
    loop = GLib.MainLoop()
    overlay = Overlay()
    loop.run()
