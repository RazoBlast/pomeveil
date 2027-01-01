"""Run with python3 tests/aria_screen.py. No desktop, screen or network access."""
import importlib.util
import io
import json
from pathlib import Path
import unittest
from unittest.mock import patch

from PIL import Image

spec = importlib.util.spec_from_file_location("screen", Path(__file__).resolve().parents[1] / "src/aria/live/screen.py")
screen = importlib.util.module_from_spec(spec)
spec.loader.exec_module(screen)


class ScreenTests(unittest.TestCase):
    def setUp(self):
        self.target = {"display": ["DP-2", 7]}
        self.output = {"id": 7, "name": "DP-2", "x": 900, "y": 0, "width": 600,
                       "height": 400, "scale": 2, "transform": 0, "dpmsStatus": True}
        self.calls = []
        self.mock = patch.object(screen.sp, "check_output", side_effect=self.response)
        self.mock.start()
        self.addCleanup(self.mock.stop)

    def response(self, cmd, **kwargs):
        self.calls.append(cmd)
        if cmd == ["hyprctl", "-j", "monitors"]:
            return json.dumps([self.output]).encode()
        if cmd == ["hyprctl", "-j", "layers"]:
            return json.dumps({"DP-2":{"levels":{"3":[{"pid":screen.os.getppid(),
                "namespace":"pomeveil-aria","x":960,"y":20,"w":50,"h":60}]}}}).encode()
        if cmd == ["grim", "-o", "DP-2", "-t", "ppm", "-"]:
            raw = io.BytesIO()
            Image.new("RGB",(600,400),"white").save(raw,"PPM")
            return raw.getvalue()
        raise ValueError("Unexpected or invalid capture")

    def test_field_binding(self):
        field = object()
        binding = (field, 4)
        self.assertTrue(screen.same_field(binding, field, 4))
        self.assertFalse(screen.same_field(binding, object(), 4))
        self.assertFalse(screen.same_field(binding, field, 5))
        self.assertFalse(screen.same_field(None, field, 4))

    def test_monitor(self):
        with patch.object(screen, "unlocked",return_value=True):
            window = screen.current(self.target)
            self.assertEqual(window["size"], [300,200])
            picture = screen.snapshot(self.target,window)
            self.assertEqual(picture.getpixel((130,50)),(32,32,32))
            self.assertEqual(picture.getpixel((10,10)),(255,255,255))

    def test_disconnect(self):
        self.output["id"] = 8
        with self.assertRaises(StopIteration):
            screen.current(self.target)
        self.assertFalse(any(c[0]=="grim" for c in self.calls))

    def test_locked(self):
        with patch.object(screen, "Reader"),patch.object(screen,"unlocked",return_value=False),patch.object(screen.sys,"stdin",io.StringIO("read\n")):
            screen.read(self.target)
        self.assertFalse(any(c[0]=="grim" for c in self.calls))

    def test_window_does_not_fall_back(self):
        with self.assertRaises(ValueError):
            screen.capture("123")
        self.assertEqual(self.calls,[["grim","-T","123","-t","ppm","-"]])

    def test_no_monitor_input(self):
        with patch.object(screen, "Reader"),patch.object(screen,"unlocked",return_value=True),patch.object(screen.sys,"stdin",io.StringIO('read\n{"revision":1,"op":"back"}\n')),patch.object(screen.sys,"stdout",io.StringIO()) as output,patch.object(screen,"control") as control:
            screen.Reader.return_value.words.return_value=[]
            screen.read(self.target)
            control.assert_not_called()
            self.assertEqual(json.loads(output.getvalue().splitlines()[0])["logical"],[300,200])


if __name__ == "__main__":
    unittest.main()
