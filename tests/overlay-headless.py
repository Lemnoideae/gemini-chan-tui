import importlib.util
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

import cairo

spec = importlib.util.spec_from_file_location('wayland_overlay', Path(__file__).resolve().parents[1] / 'overlay/wayland_overlay.py')
if spec is None or spec.loader is None:
    raise RuntimeError('Cannot load Wayland overlay module')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class OverlayHeadlessTest(unittest.TestCase):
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
            before = shell.set_margin.call_count
            overlay.apply_config()
            overlay.apply_config()
            self.assertEqual(overlay.current_margin, (54, 64))
            self.assertEqual(shell.set_margin.call_count, before)
            overlay.drag_end(None, -30, -40)
            send.assert_called_once_with({'type': 'set_config', 'patch': {'marginX': 54, 'marginY': 64}})
            self.assertFalse(overlay.dragging)
            overlay.apply_config()  # old snapshot can arrive before persistence is acknowledged
            self.assertEqual(overlay.current_margin, (54, 64))
            overlay.snap['overlayConfig'].update(marginX=54, marginY=64)
            overlay.apply_config()
            self.assertEqual(overlay.current_margin, (54, 64))
            overlay.snap['overlayConfig'].update(marginX=80, anchor='top-left', size=280, layer='overlay')
            overlay.apply_config()
            self.assertEqual(overlay.current_margin, (80, 64))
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
            self.assertEqual(set(overlay.boxes), {'sprite', 'bubble', 'ctx_ring', 'quota_ring'})
            self.assertEqual(overlay.boxes['sprite'], (75, 78, 165, 220))
            self.assertTrue(overlay.hit('quota_ring', 199, 315))
            overlay.snap['overlayConfig']['showQuota'] = False
            overlay.draw(None, cairo.Context(surface), 260, 390)
            self.assertNotIn('quota_ring', overlay.boxes)


if __name__ == '__main__':
    unittest.main()
