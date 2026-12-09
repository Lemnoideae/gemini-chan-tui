import importlib.util
import os
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, call, patch

import cairo

spec = importlib.util.spec_from_file_location('wayland_overlay', Path(__file__).resolve().parents[1] / 'overlay/wayland_overlay.py')
if spec is None or spec.loader is None:
    raise RuntimeError('Cannot load Wayland overlay module')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class OverlayHeadlessTest(unittest.TestCase):
    def test_tray_pixmaps_are_square_argb(self):
        tray = importlib.import_module('tray')
        with tempfile.TemporaryDirectory() as directory:
            path = str(Path(directory) / 'icon.png')
            surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 8, 8)
            cr = cairo.Context(surface)
            cr.set_source_rgba(1, 0, 0, 0.5)
            cr.paint()
            surface.write_to_png(path)
            pixmaps = tray.load_icon_pixmaps(path)
            self.assertEqual([(w, h) for w, h, _ in pixmaps], [(24, 24), (48, 48)])
            for w, h, data in pixmaps:
                self.assertEqual(len(data), w * h * 4)
                self.assertEqual(data[:4], bytes((128, 255, 0, 0)))
            self.assertEqual(tray.load_icon_pixmaps(str(Path(directory) / 'missing.png')), [])
            self.assertEqual(tray.load_icon_pixmaps(''), [])

    def test_menu_spec_localization_and_choices(self):
        labels = {'hide': '숨기기', 'show': '보이기', 'auto': '자동', 'toy': '장난감', 'poseGroup.work': '작업', 'poseGroup.reaction': '반응', 'poseGroup.vibe': '분위기', 'quotaPool': '할당량', 'refreshQuota': '새로고침'}
        snap = {'labels': labels, 'characterVisible': True, 'config': {'language': 'ja', 'pinned': 'working'}, 'overlayConfig': {'anchor': 'top-left'}, 'toy': {'kind': 'yarn'}, 'quota': {'selection': 'p1', 'pools': [{'id': 'p1', 'label': 'Pro'}]}, 'actions': [{'id': 'working', 'label': 'Working', 'group': 'work'}, {'id': 'wave', 'label': 'Wave', 'group': 'reaction'}, {'id': 'idle', 'label': 'Idle', 'group': 'vibe'}]}
        def by_id(items, item_id):
            return next(item for item in items if item['id'] == item_id)
        spec = module.build_menu_spec(snap)
        self.assertEqual(by_id(spec, 'visibility')['label'], '숨기기')
        snap['characterVisible'] = False
        self.assertEqual(by_id(module.build_menu_spec(snap), 'visibility')['label'], '보이기')
        poses = by_id(spec, 'poses')['children']
        for group in ('work', 'reaction', 'vibe'):
            self.assertEqual(len(by_id(poses, 'poseGroup.' + group)['children']), 1)
        self.assertEqual(by_id(poses, 'poseGroup.work')['label'], '작업')
        self.assertTrue(by_id(by_id(spec, 'toy')['children'], 'toyYarn')['checked'])
        pools = by_id(spec, 'quotaPool')['children']
        self.assertEqual(pools[0]['id'], 'pool.auto')
        self.assertEqual(pools[0]['command'], {'type': 'set_quota_pool', 'poolId': None})
        self.assertEqual(by_id(pools, 'pool.p1')['label'], 'Pro')
        self.assertTrue(by_id(pools, 'pool.p1')['checked'])
        self.assertEqual(by_id(pools, 'refreshQuota')['command']['name'], 'refresh_quota')
        self.assertTrue(by_id(by_id(spec, 'anchor')['children'], 'anchor.top-left')['checked'])
        languages = by_id(spec, 'language')['children']
        self.assertEqual([entry['label'] for entry in languages], ['한국어', 'English', '日本語', '简体中文', '繁體中文'])
        self.assertTrue(by_id(languages, 'language.ja')['checked'])
        snap['quota']['selection'] = None
        self.assertTrue(by_id(by_id(module.build_menu_spec(snap), 'quotaPool')['children'], 'pool.auto')['checked'])

    def test_skin_submenu_is_one_level_in_overlay_and_tray(self):
        snap = {'config': {'skin': 'pajamas'}, 'labels': {'skin': 'Outfit', 'skinAuto': 'Auto', 'skinDefault': 'Default'}, 'availableSkins': [{'id': 'default', 'name': 'Default'}, {'id': 'pajamas', 'label': 'Pajamas'}]}
        for menu in (module.build_menu_spec(snap), module.build_tray_menu_spec(snap)):
            skin = next(item for item in menu if item['id'] == 'skin')
            self.assertEqual(skin['kind'], 'submenu')
            self.assertEqual([child['id'] for child in skin['children']], ['skin.auto', 'skin.default', 'skin.pajamas'])
            self.assertTrue(skin['children'][2]['checked'])
            self.assertEqual(skin['children'][2]['command'], {'type': 'set_skin', 'skinId': 'pajamas'})
            self.assertTrue(all(not child['children'] for child in skin['children']))

    def test_dbus_menu_layout_properties_event_and_no_bus(self):
        tray = importlib.import_module('tray')
        command = {'type': 'set_visibility', 'mode': 'toggle'}
        spec = [{'id': 'x', 'label': 'Toggle', 'kind': 'check', 'checked': True, 'command': command, 'children': []}]
        nodes, commands = tray.compile_dbusmenu(spec)
        self.assertEqual(commands[1], command)
        layout = tray.build_layout_variant(nodes, 0, -1, [])
        packed = tray.GLib.Variant('(u(ia{sv}av))', (1, layout)).unpack()
        self.assertEqual(packed[1][2][0][0], 1)
        properties = tray.build_group_properties(nodes, [1], ['label', 'toggle-state'])
        self.assertEqual(properties[0][1]['label'].unpack(), 'Toggle')
        self.assertEqual(properties[0][1]['toggle-state'].unpack(), 1)
        self.assertEqual(tray.build_layout_variant(nodes, 0, 0, [])[2], [])
        with patch.object(tray.Gio, 'bus_get_sync', side_effect=tray.GLib.Error('no session bus')):
            dispatched = Mock()
            instance = tray.StatusNotifierTray(on_command=dispatched)
        self.assertFalse(instance.available)
        instance.sync(spec, logo_path=None, tooltip='test')
        instance.event(1, 'clicked')
        dispatched.assert_called_once_with(command)
        instance.event(1, 'hovered')
        dispatched.assert_called_once()
        invocation = Mock()
        instance._method_call(None, None, '/MenuBar', 'com.canonical.dbusmenu', 'GetLayout', tray.GLib.Variant('(iias)', (0, -1, [])), invocation)
        self.assertEqual(invocation.return_value.call_args.args[0].unpack()[0], 1)
        instance._method_call(None, None, '/MenuBar', 'com.canonical.dbusmenu', 'GetGroupProperties', tray.GLib.Variant('(aias)', ([1], ['label'])), invocation)
        self.assertEqual(invocation.return_value.call_args.args[0].unpack()[0][0][0], 1)
        dispatched.reset_mock()
        instance._method_call(None, None, '/MenuBar', 'com.canonical.dbusmenu', 'Event', tray.GLib.Variant('(isvu)', (1, 'clicked', tray.GLib.Variant('s', ''), 0)), invocation)
        dispatched.assert_called_once_with(command)
        instance.stop()
        instance.stop()

    def test_shared_popover_menu_actions_and_keyboard_mode(self):
        received = Mock()
        spec = [{'kind': 'check', 'label': 'Check', 'checked': True, 'command': {'type': 'check'}}, {'kind': 'separator'}, {'kind': 'normal', 'label': 'Run', 'command': {'type': 'run'}}]
        model, group = module.build_popover_menu(spec, received)
        self.assertEqual(model.get_n_items(), 2)
        self.assertTrue(group.lookup_action('a0').get_state().unpack())
        group.lookup_action('a0').activate(None)
        received.assert_called_with({'type': 'check'})
        group.lookup_action('a1').activate(None)
        received.assert_called_with({'type': 'run'})
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.snap = {}
        overlay.popover = None
        overlay.area = Mock()
        overlay.window = Mock()
        popover = Mock()
        shell = SimpleNamespace(KeyboardMode=SimpleNamespace(ON_DEMAND='on', NONE='none'), set_keyboard_mode=Mock())
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module.Gtk.PopoverMenu, 'new_from_model_full', return_value=popover) as factory, patch.object(module, '_disable_popover_autohide') as disable:
            overlay.right_click(None, 1, 10, 20)
            self.assertIs(factory.call_args.args[1], module.Gtk.PopoverMenuFlags.NESTED)
            disable.assert_called_once_with(popover)
            shell.set_keyboard_mode.assert_called_once_with(overlay.window, 'on')
            closed = next(args[1] for args, _ in popover.connect.call_args_list if args[0] == 'closed')
            closed(popover)
            shell.set_keyboard_mode.assert_called_with(overlay.window, 'none')
            popover.popup.assert_called_once()

    @staticmethod
    def make_ring(kind, snap):
        ring = module.RingWindow.__new__(module.RingWindow)
        ring.kind = kind
        ring.pos_field = 'ctxPos' if kind == 'ctx' else 'quotaPos'
        ring.snap = snap
        ring.card_open = False
        ring.dragging = False
        ring.current_margin = (0, 0)
        ring.pending_position = None
        ring.old_position = None
        ring.shell_layout = None
        ring.margin_layout = None
        ring.size_layout = None
        ring.popover = None
        ring.popover_peers = None
        ring.pending_drag = None
        ring.drag_tick_id = 0
        ring.draw_key = None
        ring.window = Mock()
        ring.area = Mock()
        return ring

    @staticmethod
    def fake_shell():
        return SimpleNamespace(Layer=SimpleNamespace(TOP='top', OVERLAY='overlay'), Edge=SimpleNamespace(TOP='top', BOTTOM='bottom', LEFT='left', RIGHT='right'), KeyboardMode=SimpleNamespace(ON_DEMAND='on', NONE='none'), set_layer=Mock(), set_anchor=Mock(), set_margin=Mock(), set_keyboard_mode=Mock())

    def test_click_ring_visibility_toggle_and_reset(self):
        snap = {'characterVisible': True, 'overlayConfig': {'ctxRingDisplay': 'click', 'quotaRingDisplay': 'hidden'}}
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.snap = snap
        overlay.rings_revealed = False
        overlay.current_margin = (24, 24)
        overlay.ctx_window = self.make_ring('ctx', snap)
        overlay.quota_window = self.make_ring('quota', snap)
        overlay.dragging = False
        overlay.pending_drag = None
        overlay.drag_tick_id = 0
        overlay.area = Mock()
        overlay.popover = None
        overlay.boxes = {'sprite': (0, 0, 100, 100)}
        with patch.object(module, 'Gtk4LayerShell', self.fake_shell()), patch.object(module, 'send') as send:
            overlay.sync_rings()
            overlay.ctx_window.window.set_visible.assert_called_with(False)
            overlay.drag_begin(None, 10, 10)
            overlay.drag_end(None, 0, 0)
            self.assertTrue(overlay.rings_revealed)
            overlay.ctx_window.window.set_visible.assert_called_with(True)
            send.assert_called_with({'type': 'action', 'name': 'pet'})
            overlay.drag_begin(None, 10, 10)
            overlay.drag_end(None, 0, 0)
            self.assertFalse(overlay.rings_revealed)
            overlay.rings_revealed = True
            overlay.snap = {**snap, 'characterVisible': False}
            overlay.sync_rings()
            self.assertFalse(overlay.rings_revealed)
            overlay.rings_revealed = True
            overlay.snap = {**snap, 'overlayConfig': {'showCharacter': False, 'ctxRingDisplay': 'click'}}
            overlay.sync_rings()
            self.assertFalse(overlay.rings_revealed)

    def test_ring_default_margins_and_independent_drag(self):
        for anchor in ('top-left', 'top-right', 'bottom-left', 'bottom-right'):
            self.assertEqual(module.default_ring_margins('ctx', anchor, 24, 30, 300, 316), (334, 38))
            self.assertEqual(module.default_ring_margins('quota', anchor, 24, 30, 300, 316), (420, 38))
        snap = {'characterVisible': True, 'overlayConfig': {'anchor': 'bottom-right', 'ctxPos': None, 'quotaPos': None}}
        shell = self.fake_shell()
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module.GLib, 'idle_add'), patch.object(module, 'send') as send:
            for kind, field in (('ctx', 'ctxPos'), ('quota', 'quotaPos')):
                ring = self.make_ring(kind, snap)
                ring.sync(snap, 24, 30, 300, 316)
                origin = ring.current_margin
                ring.drag_begin(None, 0, 0)
                ring.drag_update(None, -20, -30)
                self.assertEqual(ring.current_margin, (origin[0] + 20, origin[1] + 30))
                ring.drag_end(None, -20, -30)
                expected = {'marginX': origin[0] + 20, 'marginY': origin[1] + 30}
                send.assert_called_with({'type': 'set_config', 'patch': {field: expected}})
                ring.sync(snap, 24, 30, 300, 316)
                self.assertEqual(ring.current_margin, (expected['marginX'], expected['marginY']))
                acknowledged = {'characterVisible': True, 'overlayConfig': dict(snap['overlayConfig'], **{field: expected})}
                ring.sync(acknowledged, 24, 30, 300, 316)
                self.assertIsNone(ring.pending_position)
                ring.sync(snap, 50, 40, 300, 316)
                self.assertEqual(ring.current_margin, module.default_ring_margins(kind, 'bottom-right', 50, 40, 300, 316))

    def test_ring_cards_controls_and_right_click(self):
        shell = self.fake_shell()
        snap = {'characterVisible': True, 'overlayConfig': {'ctxReadout': 'percent'}, 'context': {'available': True, 'percent': 62, 'usedText': '62k', 'limitText': '100k', 'cacheHitPct': 20}, 'quota': {'selected': {'id': 'one', 'percent': 60}, 'pools': [{'id': 'one', 'percent': 60, 'countdown': '1h'}, {'id': 'two', 'percent': 20, 'countdown': '2h'}]}}
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module.GLib, 'idle_add'), patch.object(module, 'send') as send:
            for kind in ('ctx', 'quota'):
                ring = self.make_ring(kind, snap)
                ring.drag_begin(None, 10, 10)
                ring.drag_end(None, 0, 0)
                self.assertTrue(ring.card_open)
                width, height = ring.dimensions()
                self.assertEqual(width, 252)
                ring.update_region()
                region = ring.window.get_surface.return_value.set_input_region.call_args.args[0]
                badge, card = ring.rectangles()
                self.assertTrue(region.contains_point(badge[0] + 38, badge[1] + 38))
                self.assertTrue(region.contains_point(card[0] + 10, card[1] + 10))
                self.assertFalse(region.contains_point(10, height - 38))
                cr = cairo.Context(cairo.ImageSurface(cairo.FORMAT_ARGB32, width, height))
                ring.draw(None, cr, width, height)
                empty = {'characterVisible': True, 'overlayConfig': {}, 'context': {'available': False}, 'quota': {'pools': []}}
                ring.snap = empty
                ring.draw(None, cr, width, height)
                ring.snap = snap
                ring.middle_click(None, 1, 0, 0)
                if kind == 'ctx':
                    send.assert_called_with({'type': 'set_config', 'patch': {'ctxReadout': 'tokens'}})
                    self.assertFalse(ring.scroll(None, 0, 1))
                else:
                    send.assert_called_with({'type': 'action', 'name': 'refresh_quota'})
                    self.assertTrue(ring.scroll(None, 0, -1))
                    send.assert_called_with({'type': 'cycle_quota_pool', 'delta': -1})
                popover = Mock()
                with patch.object(module.Gtk.PopoverMenu, 'new_from_model_full', return_value=popover), patch.object(module, '_disable_popover_autohide'):
                    ring.right_click(None, 1, 3, 4)
                    shell.set_keyboard_mode.assert_called_with(ring.window, 'on')
                    closed = next(args[1] for args, _ in popover.connect.call_args_list if args[0] == 'closed')
                    closed(popover)
                    shell.set_keyboard_mode.assert_called_with(ring.window, 'none')

    def test_ring_incremental_drag_frame_clock_and_draw_dedup(self):
        shell = self.fake_shell()
        snap = {'characterVisible': True, 'overlayConfig': {'anchor': 'bottom-right'}, 'context': {'available': True, 'percent': 10}}
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module.GLib, 'idle_add'), patch.object(module, 'send') as send:
            ring = self.make_ring('ctx', snap)
            ring.sync(snap, 24, 30, 300, 316)
            origin = ring.current_margin
            ring.drag_begin(None, 0, 0)
            ring.drag_update(None, -20, -10)
            ring.drag_update(None, -15, -5)
            self.assertEqual(ring.current_margin, (origin[0] + 35, origin[1] + 15))
            ring.drag_end(None, 0, 0)
            send.assert_called_with({'type': 'set_config', 'patch': {'ctxPos': {'marginX': origin[0] + 35, 'marginY': origin[1] + 15}}})
            # FrameClock path: updates coalesce until the tick fires or drag ends.
            ring2 = self.make_ring('ctx', snap)
            ring2.sync(snap, 24, 30, 300, 316)
            base = ring2.current_margin
            clock = Mock(spec=module.Gdk.FrameClock)
            ring2.area.get_frame_clock.return_value = clock
            ring2.area.add_tick_callback.return_value = 7
            ring2.drag_begin(None, 0, 0)
            ring2.drag_update(None, -20, -10)
            ring2.drag_update(None, -30, -12)
            ring2.area.add_tick_callback.assert_called_once()
            self.assertEqual(ring2.current_margin, base)
            ring2._flush_drag(None, clock)
            self.assertEqual(ring2.current_margin, (base[0] + 30, base[1] + 12))
            ring2.drag_update(None, -10, -4)
            ring2.drag_end(None, 0, 0)
            ring2.area.remove_tick_callback.assert_called_once_with(7)
            self.assertEqual(ring2.current_margin, (base[0] + 40, base[1] + 16))
            send.assert_called_with({'type': 'set_config', 'patch': {'ctxPos': {'marginX': base[0] + 40, 'marginY': base[1] + 16}}})
            # Redraw dedup.
            ring3 = self.make_ring('ctx', snap)
            ring3.sync(snap, 24, 30, 300, 316)
            ring3.area.queue_draw.reset_mock()
            ring3.sync(snap, 24, 30, 300, 316)
            ring3.area.queue_draw.assert_not_called()
            changed = dict(snap, context={'available': True, 'percent': 11})
            ring3.sync(changed, 24, 30, 300, 316)
            ring3.area.queue_draw.assert_called_once()

    def test_disable_popover_autohide_covers_nested_submenus_and_mocks(self):
        fake = Mock()
        module._disable_popover_autohide(fake)
        fake.set_autohide.assert_called_once_with(False)
        if not module.Gtk.init_check():
            self.skipTest('GTK display unavailable')
        menu, _group = module.build_popover_menu(module.build_menu_spec({}), lambda _command: None)
        popover = module.Gtk.PopoverMenu.new_from_model_full(menu, module.Gtk.PopoverMenuFlags.NESTED)
        module._disable_popover_autohide(popover)
        popovers, stack = [], [popover]
        while stack:
            node = stack.pop()
            if isinstance(node, module.Gtk.Popover):
                popovers.append(node)
            child = node.get_first_child()
            while child is not None:
                stack.append(child)
                child = child.get_next_sibling()
        self.assertGreater(len(popovers), 1)
        self.assertTrue(all(node.get_autohide() is False for node in popovers))

    def test_popover_lifecycle_across_windows(self):
        shell = self.fake_shell()
        ring = self.make_ring('ctx', {'overlayConfig': {}})
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.snap = {}
        overlay.popover = None
        overlay.area = Mock()
        overlay.window = Mock()
        overlay.ctx_window = ring
        overlay.quota_window = self.make_ring('quota', {'overlayConfig': {}})
        ring.popover_peers = overlay._popover_peers
        popovers = [Mock(), Mock()]
        for popover in popovers:
            popover.get_visible.return_value = False
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module, 'send') as send, \
                patch.object(module.Gtk.PopoverMenu, 'new_from_model_full', side_effect=popovers) as factory, patch.object(module, '_disable_popover_autohide') as disable, patch.object(module.Gtk.EventControllerKey, 'new', return_value=Mock()):
            overlay.right_click(None, 1, 1, 1)
            popover = popovers[0]
            self.assertIs(factory.call_args.args[1], module.Gtk.PopoverMenuFlags.NESTED)
            disable.assert_called_with(popover)
            shell.set_keyboard_mode.assert_called_with(overlay.window, 'on')
            # Escape closes the popover.
            key = popover.add_controller.call_args.args[0]
            handler = next(args[1] for args, _ in key.connect.call_args_list if args[0] == 'key-pressed')
            self.assertFalse(handler(key, module.Gdk.KEY_a, 0, 0))
            popover.popdown.assert_not_called()
            self.assertTrue(handler(key, module.Gdk.KEY_Escape, 0, 0))
            popover.popdown.assert_called_once()
            popover.popdown.reset_mock()
            popover.get_visible.return_value = True
            # Opening another window's menu dismisses the first.
            ring.right_click(None, 1, 2, 2)
            popover.popdown.assert_called_once()
            popovers[1].get_visible.return_value = True
            # Window deactivation after having been active closes the menu; before that it does not.
            ring.window.is_active.return_value = False
            ring._popover_active_changed(ring.window)
            popovers[1].popdown.assert_not_called()
            ring.window.is_active.return_value = True
            ring._popover_active_changed(ring.window)
            ring.window.is_active.return_value = False
            ring._popover_active_changed(ring.window)
            popovers[1].popdown.assert_called_once()
            # Menu item activation pops down and sends the command.
            popovers[1].popdown.reset_mock()
            group = ring.area.insert_action_group.call_args.args[1]
            group.lookup_action('a0').activate(None)
            popovers[1].popdown.assert_called_once()
            send.assert_called_with({'type': 'set_visibility', 'mode': 'toggle'})
            # Closed restores keyboard mode.
            closed = next(args[1] for args, _ in popovers[1].connect.call_args_list if args[0] == 'closed')
            closed(popovers[1])
            shell.set_keyboard_mode.assert_called_with(ring.window, 'none')
            # A press while a menu is open dismisses it and suppresses the tap.
            send.reset_mock()
            overlay.dragging = False
            overlay.drag_tick_id = 0
            overlay.pending_drag = None
            overlay.boxes = {'sprite': (0, 0, 100, 100)}
            popovers[1].get_visible.return_value = True
            overlay.drag_begin(None, 10, 10)
            popovers[1].popdown.assert_called()
            overlay.drag_end(None, 0, 0)
            send.assert_not_called()
            popovers[0].get_visible.return_value = False
            popovers[1].get_visible.return_value = False
            overlay.drag_begin(None, 10, 10)
            overlay.drag_end(None, 0, 0)
            send.assert_called_with({'type': 'action', 'name': 'pet'})
            # Ring tap is suppressed the same way.
            popovers[1].get_visible.return_value = True
            ring.drag_begin(None, 5, 5)
            ring.drag_end(None, 0, 0)
            self.assertFalse(ring.card_open)
            popovers[1].get_visible.return_value = False
            ring.drag_begin(None, 5, 5)
            ring.drag_end(None, 0, 0)
            self.assertTrue(ring.card_open)

    def test_tray_menu_is_flattened_to_one_level(self):
        snap = {'labels': {}, 'overlayConfig': {}, 'config': {}, 'actions': [{'id': 'a', 'group': 'work', 'label': 'A'}, {'id': 'b', 'group': 'reaction'}, {'id': 'c', 'group': 'vibe'}]}
        nested = module.build_menu_spec(snap)
        flat = module.build_tray_menu_spec(snap)
        self.assertTrue(any(entry['kind'] == 'submenu' and any(c['kind'] == 'submenu' for c in entry['children']) for entry in nested))
        for entry in flat:
            if entry['kind'] == 'submenu':
                self.assertFalse(any(child['kind'] == 'submenu' for child in entry['children']), entry['id'])
        ids = {entry['id'] for entry in flat}
        self.assertTrue({'ctx', 'quota'} <= ids)
        for entry in flat:
            if entry['id'] in ('ctx', 'quota'):
                self.assertEqual([child['id'].split('.')[-1] for child in entry['children']], ['always', 'click', 'hidden'])
        self.assertTrue({'poseGroup.work', 'poseGroup.reaction', 'poseGroup.vibe', 'pose.auto', 'auto', 'visibility', 'alwaysShow', 'widgets', 'actions', 'toy', 'quotaPool', 'ctxReadout', 'size', 'anchor', 'layer', 'resetPositions', 'language', 'quit'} <= ids)

        def commands(items):
            for entry in items:
                if entry.get('command'):
                    yield entry['id'], entry['command']
                yield from commands(entry.get('children', []))
        self.assertEqual(dict(commands(nested)), dict(commands(flat)))

    def test_tray_icon_name_empty_when_pixmaps_present(self):
        tray = importlib.import_module('tray')
        item = tray.StatusNotifierTray.__new__(tray.StatusNotifierTray)
        item.tooltip = 'tip'
        for pixmaps, expected in (([(1, 1, b'\x00\x00\x00\x00')], ''), ([], 'applications-other')):
            item.pixmaps = pixmaps
            name = item._get_property(None, None, None, 'org.kde.StatusNotifierItem', 'IconName').unpack()
            tooltip = item._get_property(None, None, None, 'org.kde.StatusNotifierItem', 'ToolTip').unpack()
            self.assertEqual(name, expected)
            self.assertEqual(tooltip[0], expected)

    PRESET_ORDER = ('soft', 'medium', 'strong')

    @staticmethod
    def alpha_at(surface, x, y):
        surface.flush()
        return bytes(surface.get_data())[y * surface.get_stride() + x * 4 + 3]

    def test_clamp_overlay_margins_uses_bubble_box_for_all_anchors(self):
        width, height, monitor = 284, 330, (1707, 1067)
        bx, by, bw, bh = module.bubble_rect(width)
        self.assertEqual((bx, by, bw, bh), (8, module.BUBBLE_TOP_PAD, 268, module.BUBBLE_H))
        self.assertEqual(module.SPRITE_TOP, 86)
        self.assertEqual(module.overlay_height(220), 330)
        self.assertEqual(module.overlay_width(100), 284)
        clamp = lambda mx, my, anchor, mon=monitor: module.clamp_overlay_margins(mx, my, anchor, width, height, mon)
        self.assertEqual(clamp(-999, -999, 'bottom-right'), (-8, 0))
        self.assertEqual(clamp(99999, 99999, 'bottom-right'), (1707 - (width - bx), 1067 - (height - by)))
        self.assertEqual(clamp(-999, -999, 'bottom-left'), (-8, 0))
        self.assertEqual(clamp(99999, 99999, 'bottom-left'), (1707 - (bx + bw), 1067 - (height - by)))
        self.assertEqual(clamp(-999, -999, 'top-right'), (-8, -by))
        self.assertEqual(clamp(99999, 99999, 'top-right'), (1707 - (width - bx), 1067 - height))
        self.assertEqual(clamp(-999, -999, 'top-left'), (-8, -by))
        self.assertEqual(clamp(99999, 99999, 'top-left'), (1707 - (bx + bw), 1067 - height))
        self.assertEqual(clamp(-5, 7, 'bottom-right'), (-5, 7))
        self.assertEqual(clamp(99999, 99999, 'bottom-right', None), (99999, 99999))
        self.assertEqual(module.clamp_overlay_margins(0, 0, 'top-left', 284, 330, (100, 100)), (-8, -10))

    def test_right_edge_metrics_and_edge_docked_dedup(self):
        self.assertEqual(module.right_edge_metrics(-8, 'bottom-right', 284), (True, 276))
        self.assertEqual(module.right_edge_metrics(-4, 'top-right', 284), (True, 280))
        self.assertEqual(module.right_edge_metrics(-3, 'top-right', 284)[0], False)
        self.assertEqual(module.right_edge_metrics(0, 'bottom-right', 284), (False, 284))
        self.assertEqual(module.right_edge_metrics(1431, 'bottom-left', 284, (1707, 1067)), (True, 276))
        self.assertEqual(module.right_edge_metrics(100, 'bottom-left', 284, (1707, 1067))[0], False)
        self.assertEqual(module.right_edge_metrics(1431, 'bottom-left', 284), (False, None))
        shell = self.fake_shell()
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.snap = {'overlayConfig': {'anchor': 'bottom-right', 'size': 160}}
        overlay.window = Mock()
        overlay.current_margin = (24, 24)
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module, 'monitor_geometry', return_value=(1707, 1067)), patch.object(module, 'send') as send:
            overlay.set_margins(100, 30)
            send.assert_not_called()
            overlay.set_margins(-50, 30)
            self.assertEqual(overlay.current_margin, (-8, 30))
            shell.set_margin.assert_any_call(overlay.window, 'right', -8)
            send.assert_called_once_with({'type': 'set_edge_docked', 'docked': True})
            overlay.set_margins(-8, 40)
            overlay.set_margins(-6, 40)
            self.assertEqual(send.call_count, 1)
            overlay.set_margins(60, 40)
            self.assertEqual(send.call_args_list[-1], call({'type': 'set_edge_docked', 'docked': False}))
            overlay.set_margins(70, 40)
            self.assertEqual(send.call_count, 2)

    def test_apply_config_reclamps_when_size_shrinks(self):
        shell = self.fake_shell()
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.snap = {'overlayConfig': {'anchor': 'bottom-right', 'size': 280, 'marginX': -90, 'marginY': 24}}
        overlay.window = Mock()
        overlay.area = Mock()
        overlay.dragging = False
        overlay.layout_key = None
        overlay.margin_key = None
        overlay.current_margin = (0, 0)
        overlay.cache = module.OrderedDict()
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module, 'monitor_geometry', return_value=(1707, 1067)), patch.object(module, 'send'):
            overlay.apply_config()
            self.assertEqual(overlay.current_margin[0], -90)
            overlay.snap['overlayConfig']['size'] = 160
            overlay.apply_config()
            self.assertEqual(overlay.current_margin[0], -8)

    def test_docked_edge_peek_aligns_clipped_edge_to_desktop_edge(self):
        with tempfile.TemporaryDirectory() as directory:
            path = str(Path(directory) / 'peek.png')
            cairo.ImageSurface(cairo.FORMAT_ARGB32, 392, 252).write_to_png(path)
            for shadow in ('off', 'medium'):
                overlay = module.Overlay.__new__(module.Overlay)
                overlay.cache = module.OrderedDict()
                overlay.boxes = {}
                overlay.snap = {'overlayConfig': {'size': 220, 'shadow': shadow}, 'framePath': path, 'poseLayout': {'align': 'right', 'clipRightRatio': 0.25}}
                surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 366, 330)
                overlay.draw(None, cairo.Context(surface), 366, 330)
                x, _y, w, _h = overlay.boxes['sprite']
                self.assertLessEqual(abs(x + w - (12 + 342)), 1)  # undocked keeps the sprite's own right edge
                overlay.edge_docked = True
                overlay.edge_right_x = 300
                overlay.draw(None, cairo.Context(surface), 366, 330)
                x, _y, w, _h = overlay.boxes['sprite']
                self.assertLessEqual(abs(x + w - 300), 1)
                self.assertEqual(self.alpha_at(surface, 301, 200), 0)

    def test_shadow_presets_produce_ordered_pixel_alpha(self):
        self.assertIsNone(module.SHADOW_PRESETS['off'])
        self.assertIsNone(module.shadow_preset({'shadow': 'off'}))
        self.assertIs(module.shadow_preset({}), module.SHADOW_PRESETS['medium'])
        sprite = cairo.ImageSurface(cairo.FORMAT_ARGB32, 60, 60)
        sc = cairo.Context(sprite)
        sc.set_source_rgba(1, 1, 1, 1)
        sc.paint()
        self.assertIsNone(module.make_sprite_shadow(sprite, 60, 60, 1.0, 1.0, None))
        centre, below = {}, {}
        for name in self.PRESET_ORDER:
            preset = module.SHADOW_PRESETS[name]
            result = module.make_sprite_shadow(sprite, 60, 60, 1.0, 1.0, preset)
            self.assertIsNotNone(result)
            shadow, pad = result
            self.assertEqual(shadow.get_width(), 60 + 2 * pad)
            centre[name] = self.alpha_at(shadow, pad + 30, pad + 30)
            below[name] = self.alpha_at(shadow, pad + 30, pad + 60 + 2)
            self.assertGreater(centre[name], 0)
            self.assertAlmostEqual(centre[name], preset['alpha'] * 255, delta=12)
        self.assertLess(centre['soft'], centre['medium'])
        self.assertLess(centre['medium'], centre['strong'])
        self.assertGreater(below['strong'], 0)
        scaled = cairo.ImageSurface(cairo.FORMAT_ARGB32, 90, 90)
        scaled.set_device_scale(1.5, 1.5)
        cairo.Context(scaled).paint_with_alpha(1)
        shadow, pad = module.make_sprite_shadow(scaled, 60, 60, 1.5, 1.5, module.SHADOW_PRESETS['medium'])
        self.assertEqual(shadow.get_device_scale(), (1.5, 1.5))
        self.assertGreater(shadow.get_width(), 90)

    def test_bubble_toy_ring_and_card_shadows_respect_preset(self):
        def render(draw, preset):
            surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 260, 220)
            draw(cairo.Context(surface), preset)
            return surface
        box = lambda cr, preset: module.draw_rounded_shadow(cr, 40, 40, 100, 60, 12, preset)
        circle = lambda cr, preset: module.draw_circle_shadow(cr, 100, 100, 31, preset)
        ring = lambda cr, preset: module.draw_ring_badge(cr, 100, 100, 50, 'CTX', (0.5, 0.8, 0.9), (0.2, 0.2, 0.2), None, preset)
        card = lambda cr, preset: self.card_for(preset).draw_card(cr, (40, 40, 100, 60))
        probes = ((box, 90, 40 + 60 + 4), (circle, 100, 100 + 31 + 4), (ring, 100, 100 + 31 + 4), (card, 90, 40 + 60 + 4))
        for draw, px, py in probes:
            self.assertEqual(self.alpha_at(render(draw, None), px, py), 0, draw)
            levels = [self.alpha_at(render(draw, module.SHADOW_PRESETS[name]), px, py) for name in self.PRESET_ORDER]
            self.assertTrue(all(level > 0 for level in levels), (draw, levels))
            self.assertLess(levels[0], levels[2], (draw, levels))
        hud_overlay = module.Overlay.__new__(module.Overlay)
        for preset, expect in ((None, False), (module.SHADOW_PRESETS['strong'], True)):
            hud, _boxes = hud_overlay._render_hud(284, 330, 220, 1.0, 1.0, True, 'hello', 'normal', 'yarn', preset)
            bx, by, bw, bh = module.bubble_rect(284)
            self.assertEqual(self.alpha_at(hud, bx + 20, by + bh + 3) > 0, expect)
            self.assertEqual(self.alpha_at(hud, 142 - 46 + 2, module.SPRITE_TOP + 220 + 2 + 16 + 3) > 0, expect)

    def card_for(self, preset):
        name = next((key for key, value in module.SHADOW_PRESETS.items() if value is preset), 'off')
        ring = self.make_ring('ctx', {'overlayConfig': {'shadow': name}, 'context': {'available': False}})
        return ring

    def test_ring_window_geometry_has_shadow_padding_but_tight_input_region(self):
        snap = {'overlayConfig': {'anchor': 'bottom-right'}, 'quota': {'pools': []}}
        ring = self.make_ring('ctx', snap)
        self.assertEqual(ring.dimensions(), (92, 92))
        badge, card = ring.rectangles()
        self.assertEqual(badge, (8, 8, 76, 76))
        self.assertIsNone(card)
        ring.card_open = True
        width, height = ring.dimensions()
        self.assertEqual((width, height), (252, 92 + 8 + 150 + 10))
        badge, card = ring.rectangles()
        self.assertEqual(badge, (width - 92 + 8, height - 92 + 8, 76, 76))
        self.assertEqual(card, (10, 10, 232, 150))
        snap['overlayConfig']['anchor'] = 'top-left'
        badge, card = ring.rectangles()
        self.assertEqual(badge, (8, 8, 76, 76))
        self.assertEqual(card, (10, 100, 232, 150))
        # Shadow changes force a redraw; identical snapshots do not.
        shell = self.fake_shell()
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module.GLib, 'idle_add'):
            fresh = self.make_ring('ctx', {'characterVisible': True, 'overlayConfig': {'shadow': 'soft'}})
            fresh.sync(fresh.snap, 24, 30, 300, 316)
            fresh.area.queue_draw.reset_mock()
            fresh.sync(fresh.snap, 24, 30, 300, 316)
            fresh.area.queue_draw.assert_not_called()
            fresh.sync({'characterVisible': True, 'overlayConfig': {'shadow': 'strong'}}, 24, 30, 300, 316)
            fresh.area.queue_draw.assert_called_once()

    def test_shadow_menu_is_one_level_in_tray_and_popover(self):
        snap = {'labels': {'shadow': 'Shadow', 'shadow.soft': 'Soft'}, 'overlayConfig': {'shadow': 'soft'}, 'config': {}}
        for spec in (module.build_menu_spec(snap), module.build_tray_menu_spec(snap)):
            entry = next(item for item in spec if item['id'] == 'shadow')
            self.assertEqual(entry['kind'], 'submenu')
            self.assertEqual(entry['label'], 'Shadow')
            self.assertEqual([child['id'] for child in entry['children']], ['shadow.off', 'shadow.soft', 'shadow.medium', 'shadow.strong'])
            self.assertEqual(next(child for child in entry['children'] if child['checked'])['id'], 'shadow.soft')
            self.assertEqual(entry['children'][3]['command'], {'type': 'set_config', 'patch': {'shadow': 'strong'}})
            self.assertEqual(entry['children'][1]['label'], 'Soft')
        for item in module.build_tray_menu_spec(snap):
            if item['kind'] == 'submenu':
                self.assertFalse(any(child['kind'] == 'submenu' for child in item['children']), item['id'])

    def test_clamp_ring_margins_across_all_anchors_and_card_states(self):
        ring_snap = {'overlayConfig': {'anchor': 'bottom-right'}, 'quota': {'pools': []}}
        ring = self.make_ring('ctx', ring_snap)
        closed_rect = module.ring_visible_rect(*ring.rectangles())
        self.assertEqual(closed_rect, (15, 15, 62, 62))
        for anchor in ('bottom-right', 'bottom-left', 'top-right', 'top-left'):
            self.assertEqual(module.clamp_ring_margins(-99, -99, anchor, 92, 92, closed_rect, (1707, 1067)), (-15, -15))
            self.assertEqual(module.clamp_ring_margins(9999, 9999, anchor, 92, 92, closed_rect, (1707, 1067)), (1630, 990))
            self.assertEqual(module.clamp_ring_margins(-99, 9999, anchor, 92, 92, closed_rect, None), (-15, 9999))
        ring.card_open = True
        w, h = ring.dimensions()
        open_rect = module.ring_visible_rect(*ring.rectangles())
        self.assertEqual(open_rect, (10, 10, 232, 235))
        self.assertEqual(module.clamp_ring_margins(-99, -99, 'bottom-right', w, h, open_rect, (1707, 1067)), (-10, -15))
        self.assertEqual(module.clamp_ring_margins(9999, 9999, 'bottom-right', w, h, open_rect, (1707, 1067)), (1465, 817))
        self.assertEqual(module.clamp_ring_margins(-99, -99, 'top-left', w, h, open_rect, (1707, 1067)), (-10, -10))
        self.assertEqual(module.clamp_ring_margins(9999, 9999, 'top-left', w, h, open_rect, (1707, 1067)), (1465, 822))

    def test_ring_edge_drag_clamps_without_runaway_and_reverses_without_deadzone(self):
        shell = self.fake_shell()
        snap = {'characterVisible': True, 'overlayConfig': {'anchor': 'bottom-right', 'ctxPos': {'marginX': 1620, 'marginY': 24}}, 'context': {'available': True, 'percent': 40}}
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module, 'monitor_geometry', return_value=(1707, 1067)), patch.object(module.GLib, 'idle_add'), patch.object(module, 'send'):
            ring = self.make_ring('ctx', snap)
            ring.sync(snap, 24, 30, 300, 316)
            self.assertEqual(ring.current_margin, (1620, 24))
            ring.drag_begin(None, 20, 20)
            # Push past the left desktop edge (1630 limit): margin stays capped at 1630, never 7612.
            ring.drag_update(None, -11, 0)
            self.assertEqual(ring.current_margin[0], 1630)
            ring.drag_update(None, -11, 0)
            self.assertEqual(ring.current_margin[0], 1630)
            # Reversing from clamped dx=-11 to dx=-6 moves right immediately without deadzone.
            ring.drag_update(None, -6, 0)
            self.assertEqual(ring.current_margin[0], 1625)
            ring.drag_end(None, 0, 0)
            # Push past the anchored right edge (-15 limit) and reverse.
            snap['overlayConfig']['ctxPos'] = {'marginX': -5, 'marginY': 24}
            ring.sync(snap, 24, 30, 300, 316)
            ring.drag_begin(None, 20, 20)
            ring.drag_update(None, 12, 0)
            self.assertEqual(ring.current_margin[0], -15)
            ring.drag_update(None, 12, 0)
            ring.drag_update(None, 7, 0)
            self.assertEqual(ring.current_margin[0], -10)
            ring.drag_end(None, 0, 0)
            # Unclamped sub-pixel moves still accumulate instead of getting eaten by residual.
            snap['overlayConfig']['ctxPos'] = {'marginX': 500, 'marginY': 100}
            ring.sync(snap, 24, 30, 300, 316)
            ring.drag_begin(None, 20, 20)
            ring.drag_update(None, -6, 0)
            self.assertEqual(ring.current_margin[0], 506)
            ring.drag_update(None, -0.4, 0)
            self.assertEqual(ring.current_margin[0], 506)
            ring.drag_update(None, -0.8, 0)
            self.assertEqual(ring.current_margin[0], 507)

    def test_ring_realized_and_card_toggle_clamp_and_restore(self):
        shell = self.fake_shell()
        snap = {'characterVisible': True, 'overlayConfig': {'anchor': 'bottom-right', 'ctxPos': {'marginX': 7612, 'marginY': 0}}, 'context': {'available': True, 'percent': 50}}
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module, 'monitor_geometry', side_effect=[None, (1707, 1067), (1707, 1067), (1707, 1067)]), patch.object(module.GLib, 'idle_add'), patch.object(module, 'send'):
            ring = self.make_ring('ctx', snap)
            ring.sync(snap, 24, 30, 300, 316)
            self.assertEqual(ring.current_margin, (7612, 0))
            ring.realized()
            self.assertEqual(ring.current_margin, (1630, 0))
            snap['overlayConfig']['ctxPos'] = {'marginX': 1630, 'marginY': 0}
            ring.drag_begin(None, 10, 10)
            ring.drag_end(None, 0, 0)
            self.assertTrue(ring.card_open)
            self.assertEqual(ring.current_margin, (1465, 0))
            ring.drag_begin(None, 10, 10)
            ring.drag_end(None, 0, 0)
            self.assertFalse(ring.card_open)
            self.assertEqual(ring.current_margin, (1630, 0))

    def test_overlay_clamped_drag_reversal_has_no_deadzone(self):
        shell = self.fake_shell()
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.snap = {'overlayConfig': {'anchor': 'bottom-right', 'size': 160, 'marginX': 0, 'marginY': 24}}
        overlay.window = Mock()
        overlay.area = Mock()
        overlay.dragging = False
        overlay.grab_active = False
        overlay.layout_key = None
        overlay.margin_key = None
        overlay.current_margin = (0, 24)
        overlay.drag_residual = (0.0, 0.0)
        overlay.cache = module.OrderedDict()
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module, 'monitor_geometry', return_value=(1707, 1067)), patch.object(module, 'send'):
            overlay.drag_begin(None, 10, 10)
            overlay.drag_update(None, 15, 0)
            self.assertEqual(overlay.current_margin[0], -8)
            overlay.drag_update(None, 15, 0)
            overlay.drag_update(None, 10, 0)
            self.assertEqual(overlay.current_margin[0], -3)

    def test_ring_visibility_and_attached_follow_character(self):
        shell = self.fake_shell()
        snap = {'characterVisible': False, 'overlayConfig': {'showCharacter': False, 'showCtx': True, 'showQuota': True, 'size': 220}}
        ctx = self.make_ring('ctx', snap)
        quota = self.make_ring('quota', snap)
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.snap = snap
        overlay.current_margin = (24, 24)
        overlay.ctx_window = ctx
        overlay.quota_window = quota
        overlay.set_margins = Mock(side_effect=lambda x, y: setattr(overlay, 'current_margin', (x, y)))
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module.GLib, 'idle_add'):
            overlay.sync_rings()
            ctx.window.set_visible.assert_called_with(False)
            quota.window.set_visible.assert_called_with(False)
            snap['characterVisible'] = True
            overlay.sync_rings()
            ctx.window.set_visible.assert_called_with(True)
            quota.window.set_visible.assert_called_with(True)
            before = ctx.current_margin
            overlay._apply_drag_delta(-20, -10)
            self.assertEqual(ctx.current_margin, (before[0] + 20, before[1] + 10))

    def test_coalesced_drag_ack_then_reset_releases_stale_guard(self):
        shell = self.fake_shell()
        old = {'type': 'snapshot', 'characterVisible': True, 'overlayConfig': {'ctxPos': None, 'anchor': 'bottom-right'}}
        ring = self.make_ring('ctx', old)
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.ctx_window = ring
        overlay.quota_window = None
        overlay.current_margin = (24, 24)
        overlay.window = Mock()
        overlay.area = Mock()
        overlay.buffer = b''
        overlay.apply_config = Mock(side_effect=overlay.sync_rings)
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module.GLib, 'idle_add'), patch.object(module, 'send'):
            ring.sync(old, 24, 24, 366, 316)
            ring.drag_begin(None, 0, 0)
            ring.drag_update(None, -20, -10)
            ring.drag_end(None, -20, -10)
            position = dict(ring.pending_position)
            ack = {'type': 'snapshot', 'characterVisible': True, 'overlayConfig': {'ctxPos': position, 'anchor': 'bottom-right'}}
            payload = (module.json.dumps(ack) + '\n' + module.json.dumps(old) + '\n').encode()
            with patch.object(module.os, 'read', return_value=payload):
                overlay.read_input(None, None)
            self.assertIsNone(ring.pending_position)
            self.assertEqual(ring.current_margin, module.default_ring_margins('ctx', 'bottom-right', 24, 24, 366, 316))

    def test_snapshot_visibility_independently_gates_character(self):
        shell = self.fake_shell()
        snap = {'type': 'snapshot', 'characterVisible': True, 'overlayConfig': {'showCharacter': False, 'showCtx': True, 'showQuota': True}}
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.window = Mock()
        overlay.window.get_visible.return_value = True
        overlay.area = Mock()
        overlay.buffer = b''
        overlay.current_margin = (24, 24)
        overlay.ctx_window = self.make_ring('ctx', snap)
        overlay.quota_window = self.make_ring('quota', snap)
        overlay.apply_config = Mock(side_effect=overlay.sync_rings)
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module.GLib, 'idle_add'), patch.object(module.os, 'read', return_value=(module.json.dumps(snap) + '\n').encode()):
            self.assertTrue(overlay.read_input(None, None))
            overlay.window.set_visible.assert_called_with(False)
            overlay.ctx_window.window.set_visible.assert_called_with(True)
            overlay.quota_window.window.set_visible.assert_called_with(True)
            snap['characterVisible'] = False
            with patch.object(module.os, 'read', return_value=(module.json.dumps(snap) + '\n').encode()):
                self.assertTrue(overlay.read_input(None, None))
            overlay.ctx_window.window.set_visible.assert_called_with(False)
            overlay.quota_window.window.set_visible.assert_called_with(False)

    def test_quota_countdown_is_muted(self):
        snap = {'quota': {'selected': {'id': 'pool'}, 'pools': [{'id': 'pool', 'percent': 30, 'countdown': '1h'}]}}
        ring = self.make_ring('quota', snap)
        colors = {}

        def capture(cr, value, *_args, **_kwargs):
            colors[value] = cr.get_source().get_rgba()[:3]

        surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 232, 150)
        with patch.object(module, 'text', side_effect=capture):
            ring.draw_card(cairo.Context(surface), (0, 0, 232, 150))
        self.assertEqual(colors['pool  30%'], (0.54, 0.71, 0.97))
        self.assertEqual(colors['1h'], (0.7, 0.74, 0.8))

    def test_ring_draw_uses_fractional_scale_offscreen(self):
        snap = {'overlayConfig': {}, 'context': {'available': True, 'percent': 62}}
        ring = self.make_ring('ctx', snap)
        recording = cairo.RecordingSurface(cairo.CONTENT_COLOR_ALPHA, None)
        widget = Mock()
        widget.get_native.return_value.get_surface.return_value.get_scale.return_value = 1.5
        original = cairo.ImageSurface
        surfaces = []

        def create_surface(*args):
            surface = original(*args)
            surfaces.append(surface)
            return surface

        with patch.object(module.cairo, 'ImageSurface', side_effect=create_surface):
            ring.draw(widget, cairo.Context(recording), 80, 90)
        self.assertEqual(len(surfaces), 1)
        self.assertEqual((surfaces[0].get_width(), surfaces[0].get_height()), (138, 138))
        self.assertEqual(surfaces[0].get_device_scale(), (1.5, 1.5))
        self.assertGreater(recording.ink_extents()[2], 0)

    def test_fractional_hidpi_scale_and_physical_sprite_size(self):
        recording = cairo.RecordingSurface(cairo.CONTENT_COLOR_ALPHA, None)
        widget = Mock()
        widget.get_native.return_value.get_surface.return_value.get_scale.return_value = 1.5
        self.assertEqual(module.resolve_scale_factor(widget, cairo.Context(recording)), 1.5)
        widget.get_native.return_value.get_surface.return_value.get_scale.return_value = 2.0
        self.assertEqual(module.resolve_scale_factor(widget, cairo.Context(recording)), 2.0)
        with tempfile.TemporaryDirectory() as directory:
            path = str(Path(directory) / 'sprite.png')
            cairo.ImageSurface(cairo.FORMAT_ARGB32, 20, 20).write_to_png(path)
            overlay = module.Overlay.__new__(module.Overlay)
            scaled = overlay.image(path, 100, 80, device_scale=1.5)
            self.assertIsNotNone(scaled)
            self.assertEqual((scaled.get_width(), scaled.get_height()), (150, 120))
            self.assertEqual(scaled.get_device_scale(), (1.5, 1.5))

    def test_mouse_actions_and_scroll(self):
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.snap = {'overlayConfig': {'size': 220, 'showBubble': True}}
        overlay.boxes = {'bubble': (0, 0, 60, 30), 'sprite': (0, 40, 100, 100)}
        controller = Mock()
        with patch.object(module, 'send') as send:
            overlay.middle_click(None, 1, 10, 10)
            send.assert_called_with({'type': 'set_config', 'patch': {'showBubble': False}})
            overlay.middle_click(None, 1, 10, 50)
            send.assert_called_with({'type': 'action', 'name': 'feed'})
            controller.get_current_event.return_value.get_position.return_value = (True, 10, 50)
            self.assertTrue(overlay.scroll(controller, 0, -1))
            send.assert_called_with({'type': 'set_config', 'patch': {'size': 240}})
            overlay.dragging = False
            overlay.drag_tick_id = 0
            overlay.pending_drag = None
            overlay.drag_start = (10, 10)
            overlay.drag_end(None, 0, 0)
            send.assert_called_with({'type': 'pop_bubble'})

    def test_drag_ignores_stale_snapshots_and_applies_new_config(self):
        shell = SimpleNamespace(
            Layer=SimpleNamespace(TOP='top', OVERLAY='overlay'),
            Edge=SimpleNamespace(TOP='top', BOTTOM='bottom', LEFT='left', RIGHT='right'),
            set_layer=Mock(), set_anchor=Mock(), set_margin=Mock(),
        )
        overlay = module.Overlay.__new__(module.Overlay)
        overlay.window = Mock()
        overlay.area = Mock()
        overlay.snap = {'overlayConfig': {'anchor': 'bottom-right', 'layer': 'top', 'size': 220, 'marginX': 24, 'marginY': 24}}
        overlay.current_margin = (0, 0)
        overlay.dragging = False
        overlay.layout_key = None
        overlay.margin_key = None
        with patch.object(module, 'Gtk4LayerShell', shell), patch.object(module, 'send') as send:
            overlay.apply_config()
            overlay.apply_config()
            self.assertEqual(shell.set_layer.call_count, 1)
            self.assertEqual(shell.set_anchor.call_count, 4)
            self.assertEqual(overlay.window.set_default_size.call_count, 1)
            self.assertEqual(shell.set_margin.call_count, 2)
            overlay.drag_begin(None, 10, 10)
            overlay.drag_update(None, -30, -40)
            self.assertEqual(overlay.current_margin, (54, 64))
            send.assert_called_once_with({'type': 'grab_start'})
            overlay.drag_update(None, -10, -5)
            self.assertEqual(overlay.current_margin, (64, 69))
            self.assertEqual(send.call_count, 1)
            before = shell.set_margin.call_count
            overlay.apply_config()
            overlay.apply_config()
            self.assertEqual(overlay.current_margin, (64, 69))
            self.assertEqual(shell.set_margin.call_count, before)
            overlay.drag_end(None, -10, -5)
            self.assertEqual(
                send.call_args_list,
                [
                    call({'type': 'grab_start'}),
                    call({'type': 'grab_end'}),
                    call({'type': 'set_config', 'patch': {'marginX': 64, 'marginY': 69}}),
                ],
            )
            self.assertFalse(overlay.dragging)
            overlay.apply_config()  # old snapshot can arrive before persistence is acknowledged
            self.assertEqual(overlay.current_margin, (64, 69))
            overlay.snap['overlayConfig'].update(marginX=64, marginY=69)
            overlay.apply_config()
            self.assertEqual(overlay.current_margin, (64, 69))
            overlay.snap['overlayConfig'].update(marginX=80, anchor='top-left', size=280, layer='overlay')
            overlay.apply_config()
            self.assertEqual(overlay.current_margin, (80, 69))
            self.assertEqual(shell.set_layer.call_count, 2)
            self.assertEqual(overlay.window.set_default_size.call_count, 2)

    def test_draw_records_visible_elements_and_crops_right_edge(self):
        with tempfile.TemporaryDirectory() as directory:
            path = str(Path(directory) / 'frame.png')
            image = cairo.ImageSurface(cairo.FORMAT_ARGB32, 32, 32)
            image.write_to_png(path)
            overlay = module.Overlay.__new__(module.Overlay)
            overlay.cache = module.OrderedDict()
            overlay.boxes = {}
            overlay.snap = {
                'overlayConfig': {'size': 220, 'showCharacter': True, 'showBubble': True, 'showCtx': True, 'showQuota': True},
                'framePath': path,
                'poseLayout': {'align': 'right', 'clipRightRatio': 0.25},
                'bubble': {'text': '안녕하세요', 'style': 'love'},
                'context': {'available': True, 'percent': 60, 'usedText': '6k', 'limitText': '10k'},
                'quota': {'selected': {'percent': 30, 'id': 'Test', 'countdown': '1h'}},
                'modelName': 'model',
            }
            surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 260, 390)
            overlay.draw(None, cairo.Context(surface), 260, 390)
            self.assertEqual(set(overlay.boxes), {'sprite', 'bubble'})
            self.assertEqual(overlay.boxes['sprite'], (75, 86, 165, 220))
            overlay.snap['bubble']['style'] = 'thought'
            overlay.draw(None, cairo.Context(surface), 260, 390)
            self.assertEqual(set(overlay.boxes), {'sprite', 'bubble'})

    def test_no_diagonal_stroke_between_rings(self):
        width, height = 366, 390
        surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, width, height)
        cr = cairo.Context(surface)
        module.draw_ring_badge(cr, width // 2 - 69, 335, 9, 'CTX', (0.5, 0.8, 0.9), (0.2, 0.2, 0.2))
        module.draw_ring_badge(cr, width // 2 + 69, 335, 50, 'Quota', (0.5, 0.8, 0.9), (0.2, 0.2, 0.2))
        surface.flush()
        data = bytes(surface.get_data())
        stride = surface.get_stride()
        mid_x = width // 2
        for y in range(320, 375):
            alpha = data[y * stride + mid_x * 4 + 3]
            self.assertEqual(alpha, 0, f'Unexpected non-zero alpha {alpha} at ({mid_x}, {y})')

    def test_wide_sprite_preserves_aspect_ratio_and_caches_hud(self):
        with tempfile.TemporaryDirectory() as directory:
            path = str(Path(directory) / 'wide.png')
            image = cairo.ImageSurface(cairo.FORMAT_ARGB32, 392, 252)
            image.write_to_png(path)
            overlay = module.Overlay.__new__(module.Overlay)
            overlay.cache = module.OrderedDict()
            overlay.boxes = {}
            overlay.snap = {
                'overlayConfig': {'size': 220, 'showCharacter': True, 'showBubble': True, 'showCtx': True, 'showQuota': True},
                'framePath': path,
                'poseLayout': {'align': 'center', 'clipRightRatio': 0, 'srcWidth': 392, 'srcHeight': 252},
                'bubble': {'text': '테스트 말풍선', 'style': 'love'},
                'context': {'available': True, 'percent': 12, 'usedText': '12k', 'limitText': '100k'},
                'quota': {'selected': {'percent': 50, 'id': 'gemini:5h', 'countdown': '1h'}},
                'modelName': 'Neon',
            }
            surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 366, 390)
            overlay.draw(None, cairo.Context(surface), 366, 390)
            self.assertEqual(overlay.boxes['sprite'], (12, 86, 342, 220))
            with patch.object(module.PangoCairo, 'create_layout', wraps=module.PangoCairo.create_layout) as mock_layout:
                overlay.draw(None, cairo.Context(surface), 366, 390)
                self.assertEqual(mock_layout.call_count, 0)

    def test_cache_holds_full_120_frame_loop_without_thrashing(self):
        self.assertGreaterEqual(module.MAX_CACHE, 240)
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory) / 'base.png'
            cairo.ImageSurface(cairo.FORMAT_ARGB32, 32, 32).write_to_png(str(base))
            frames = []
            for idx in range(120):
                p = Path(directory) / f'{idx:03d}.png'
                os.symlink(base, p)
                frames.append(str(p))
            overlay = module.Overlay.__new__(module.Overlay)
            class _SpyImageSurface:
                load_count = 0

                def __new__(cls, *args, **kwargs):
                    return cairo.ImageSurface(*args, **kwargs)

                @staticmethod
                def create_from_png(path):
                    _SpyImageSurface.load_count += 1
                    return cairo.ImageSurface.create_from_png(path)

            spy_cairo = SimpleNamespace(
                FORMAT_ARGB32=cairo.FORMAT_ARGB32,
                Context=cairo.Context,
                Error=cairo.Error,
                Region=cairo.Region,
                RectangleInt=cairo.RectangleInt,
                ImageSurface=_SpyImageSurface,
            )
            with patch.object(module, 'cairo', spy_cairo):
                for p in frames:
                    self.assertIsNotNone(overlay.image(p, 342, 220, 1.0, 1.0, 32, 32))
                for p in frames:
                    self.assertIsNotNone(overlay.image(p, 342, 220, 1.0, 1.0, 32, 32))
                self.assertEqual(_SpyImageSurface.load_count, 120)
                self.assertEqual(len(overlay.cache), 120)


if __name__ == '__main__':
    unittest.main()
