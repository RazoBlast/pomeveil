"""Local OCR for the window or monitor selected in Aria settings."""
import ctypes as c
from ctypes.util import find_library
from io import BytesIO
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import weakref
import time

from PIL import Image, ImageOps

LOCAL = Path("desktop/usr")
os.environ["OMP_THREAD_LIMIT"] = "1"


class Reader:
    def __init__(self):
        lib = LOCAL / "lib/libtesseract.so.5"
        if lib.is_file():
            c.CDLL(str(LOCAL / "lib/libleptonica.so.6"), mode=c.RTLD_GLOBAL)
        self.api = t = c.CDLL(str(lib) if lib.exists() else find_library("tesseract") or "libtesseract.so.5")
        ptr, integer, text = c.c_void_p, c.c_int, c.c_char_p

        def bind(name, out, *args):
            f = getattr(t, "Tess" + name)
            f.restype, f.argtypes = out, args
            return f
        self.ctx = bind("BaseAPICreate", ptr)()
        weakref.finalize(self,bind("BaseAPIDelete",None,ptr),self.ctx)
        path = LOCAL / "share/tessdata"
        if not self.ctx or bind("BaseAPIInit3", integer, ptr, text, text)(
                self.ctx, os.fsencode(path) if path.is_dir() else None, b"eng"):
            raise RuntimeError("OCR unavailable")
        bind("BaseAPISetPageSegMode", None, ptr, integer)(self.ctx, 11)  # sparse UI text
        self.image = bind("BaseAPISetImage", None, ptr, text, integer, integer, integer, integer)
        self.tsv = bind("BaseAPIGetTsvText", ptr, ptr, integer)
        self.free = bind("DeleteText", None, ptr)
        self.clear = bind("BaseAPIClear", None, ptr)

    def words(self, original):
        # Increase small interface text to the recognizer's useful glyph height.
        gray = original.convert("L")
        if gray.resize((1, 1)).getpixel((0, 0)) < 128:
            gray = ImageOps.invert(gray)
        scale = min(2.0, 2700 / max(gray.size))
        w, h = (max(1, round(d * scale)) for d in gray.size)
        data = gray.resize((w, h), Image.Resampling.BILINEAR).tobytes()
        self.image(self.ctx, data, w, h, 1, w)
        result = self.tsv(self.ctx, 0)
        if not result:
            raise RuntimeError("OCR failed")
        try:
            rows = c.string_at(result).decode(errors="replace").splitlines()
        finally:
            self.free(result)
            self.clear(self.ctx)
        words = []
        for row in rows:
            fields = row.split("\t", 11)
            if len(fields) != 12 or fields[0] != "5" or not fields[-1].strip():
                continue
            x, y, width, height = [round(int(f) / scale) for f in fields[6:10]]
            if min(width, height) < 2:
                continue
            words.append([fields[-1].strip()[:128], x, y, width, height, int(float(fields[10]))])
            if len(words) == 650:
                break
        return words


def capture(identifier, output=False):
    # A failed window capture must never fall back to a display.
    ppm = sp.check_output(["grim", "-o" if output else "-T", identifier, "-t", "ppm", "-"], timeout=1.8, stderr=sp.DEVNULL)
    picture = Image.open(BytesIO(ppm))
    if picture.width * picture.height > 18000000:
        raise ValueError("Oversized frame")
    picture.load()
    return picture


def clients():
    return json.loads(sp.check_output(["hyprctl", "-j", "clients"], timeout=.45))


def monitor(target):
    name, number = target["display"]
    outputs = json.loads(sp.check_output(["hyprctl", "-j", "monitors"], timeout=.45))
    return next(m for m in outputs if m["name"] == name and m["id"] == number
                and not m.get("disabled") and m.get("dpmsStatus", True))


def current(target):
    if "display" in target:
        m = monitor(target)
        width, height = m["width"], m["height"]
        if m["transform"] % 2:
            width, height = height, width
        return {"monitor": m["id"], "at": [m["x"], m["y"]],
                "size": [round(width/m["scale"]), round(height/m["scale"])],
                "title": "Entire screen " + m["name"], "output": m}

    for window in clients():
        if all(window[k] == target[k] for k in ("address", "stableId", "pid", "class")):
            if window["mapped"] and not window["hidden"] and window.get("visible", True):
                return window
    raise ValueError("Window no longer visible")


SHORTCUTS = {
    "back": ("ALT", "Left"), "forward": ("ALT", "Right"),
    "scroll down": ("", "Page_Down"), "scroll up": ("", "Page_Up"),
    "next tab": ("CTRL", "Tab"), "previous tab": ("CTRL SHIFT", "Tab"),
    "new tab": ("CTRL", "t"), "address bar": ("CTRL", "l"),
    "find": ("CTRL", "f"), "zoom in": ("CTRL", "plus"),
    "zoom out": ("CTRL", "minus"), "reset zoom": ("CTRL", "0"),
}


def unlocked():
    info = sp.check_output(["loginctl", "show-session", "-p", "Active", "-p", "LockedHint",
                            "--", os.environ.get("XDG_SESSION_ID", "auto")], timeout=.6)
    return ({b"Active=yes", b"LockedHint=no"} <= set(info.splitlines())
            and sp.run(["pgrep", "-x", "hyprlock|swaylock"], stdout=sp.DEVNULL, timeout=.5).returncode == 1)


def request(code):
    # Arguments are a validated hexadecimal window address, integers, and
    # constants from SHORTCUTS. User text and OCR never enter a dispatcher.
    result = sp.check_output(["hyprctl", "eval", f"hl.dispatch(hl.dsp.{code})"], timeout=.6)
    if result.strip() != b"ok":
        raise ValueError("Dispatcher unavailable")


def focused(target):
    active = json.loads(sp.check_output(["hyprctl", "-j", "activewindow"], timeout=.5))
    return all(active.get(k) == target[k] for k in ("address", "stableId", "pid", "class"))


def same_field(binding, item, offset):
    return binding is not None and binding[0] is item and binding[1] == offset


def insert(target, text, binding):
    # Address the exact accessibility object rather than sending global key
    # events. Never replace selections, write passwords, or press Enter.
    import gi
    gi.require_version("Atspi", "2.0")
    from gi.repository import Atspi
    if text is not None and not (0 < len(text) <= 600 and text.isprintable()):
        return "invalid"
    Atspi.init()
    Atspi.set_timeout(150, 350)
    apps = [a for a in Atspi.get_desktop(0) if a.get_process_id() == target["pid"]]
    if len(apps) != 1:
        return "no-field"
    stack = [frame for frame in apps[0] if frame.get_state_set().contains(Atspi.StateType.ACTIVE)]
    if not stack and apps[0].get_child_count() == 1:
        stack = [apps[0].get_child_at_index(0)]
    start = time.monotonic()
    for _ in range(500):
        if not stack or time.monotonic() - start > 1:
            return "no-field"
        item = stack.pop()
        if not item:
            continue
        state = item.get_state_set()
        if state.contains(Atspi.StateType.FOCUSED):
            if (not state.contains(Atspi.StateType.EDITABLE)
                    or item.get_role() == Atspi.Role.PASSWORD_TEXT
                    or "EditableText" not in item.get_interfaces()
                    or item.get_n_selections() != 0):
                return "no-field"
            offset = item.get_caret_offset()
            if offset < 0 or not unlocked() or not focused(target):
                return "stale"
            if text is None:
                return (item, offset)
            if not same_field(binding, item, offset):
                return "stale"
            if not item.insert_text(offset, text, len(text.encode())):
                return "unverified"
            end = offset + len(text)
            if Atspi.Text.get_text(item, offset, end) != text:
                return "unverified"
            item.set_caret_offset(end)
            return "inserted"
        count = min(item.get_child_count(), 500 - len(stack))
        stack.extend(item.get_child_at_index(i) for i in reversed(range(count)))
    return "no-field"


def control(target, action, image, title, binding):
    window = current(target)
    operation = action["op"]
    if not unlocked() or window["title"] != title:
        return "stale"
    if re.search(r"password|keepass|bitwarden|1password|terminal|kitty|\bfoot\b|alacritty|wezterm|konsole|pinentry|polkit|ghostty|lockscreen|keyring|sudo|authenticat|vault",
                 window["class"] + " " + title, re.I):
        return "sensitive"
    if operation not in ("click", "insert", "prepare") and operation not in SHORTCUTS:
        return "invalid"
    if operation in ("prepare", "insert"):
        if not focused(target):
            return "stale"
        return insert(target, None if operation == "prepare" else action["text"], binding)
    address = "address:" + target["address"]
    # If another app has taken over since confirmation, leave it alone.
    active = json.loads(sp.check_output(["hyprctl", "-j", "activewindow"], timeout=.5))
    if active.get("pid") != os.getppid() and not focused(target):
        return "stale"
    request('focus({window="%s"})' % address)
    time.sleep(.06)
    if not focused(target):
        return "stale"
    if operation in SHORTCUTS:
        mods, key = SHORTCUTS[operation]
        request('send_shortcut({window="%s",mods="%s",key="%s"})' % (address, mods, key))
        return "navigation"
    x, y, w, h = (int(i) for i in action["rect"])
    if not (0 <= x < x + w <= image.width and 0 <= y < y + h <= image.height):
        return "invalid"
    window = current(target)
    # Do not click stale OCR, a newly opened tab, or an obscured control.
    now = capture(target["stableId"])
    patch = (x, y, x+w, y+h)
    if (now.size != image.size or now.crop(patch).tobytes() != image.crop(patch).tobytes()
            or window["title"] != title or not focused(target)):
        return "stale"
    x = window["at"][0] + round((x + w/2)*window["size"][0]/image.width)
    y = window["at"][1] + round((y + h/2)*window["size"][1]/image.height)
    request("cursor.move({x=%d,y=%d})" % (x, y))
    time.sleep(.075)
    pos = json.loads(sp.check_output(["hyprctl", "-j", "cursorpos"], timeout=.45))
    latest = current(target)
    if (pos != {"x": x, "y": y} or not focused(target)
            or any(latest[k] != window[k] for k in ("at", "size", "title"))):
        return "stale"
    request('send_shortcut({window="%s",mods="",key="mouse:272"})' % address)
    # Complete the pointer frame on Wayland clients that batch button events.
    request("cursor.move({x=%d,y=%d})" % (x+1, y))
    return "clicked"


def snapshot(target, window):
    if "display" not in target:
        return capture(window["stableId"])
    image = capture(window["output"]["name"], output=True)
    if not unlocked() or current(target)["size"] != window["size"]:
        raise ValueError("Screen changed")
    # Exclude Aria itself so that its replies do not feed back into OCR.
    layers = json.loads(sp.check_output(["hyprctl", "-j", "layers"], timeout=.45))
    levels = layers.get(window["output"]["name"], {}).get("levels", {})
    for layer in (item for group in levels.values() for item in group):
        if layer.get("namespace") != "pomeveil-aria" or layer.get("pid", os.getppid()) != os.getppid():
            continue
        x, y = layer["x"] - window["at"][0], layer["y"] - window["at"][1]
        w, h = layer["w"], layer["h"]
        sx, sy = image.width/window["size"][0], image.height/window["size"][1]
        image.paste((32,32,32), (round(x*sx),round(y*sy),round((x+w)*sx),round((y+h)*sy)))
    return image


def read(target):
    if "display" not in target and not (re.fullmatch("[0-9a-fA-F]{1,24}", target["stableId"])
            and re.fullmatch("0x[0-9a-fA-F]+", target["address"])):
        raise ValueError("Invalid window")
    reader = Reader()
    previous = image = title = None
    binding = None
    index = page = 0
    for line in sys.stdin:
        if line.strip() != "read":
            action = json.loads(line)
            saved, binding = binding, None
            status = "stale"
            if "display" not in target and image is not None and action.get("revision") == index:
                try:
                    status = control(target, action, image, title, saved)
                    if isinstance(status, tuple):
                        binding, status = status, "prepared"
                except Exception:
                    status = "unverified"
            print(json.dumps({"status": status}), flush=True)
            continue
        window = current(target)
        monitors = json.loads(sp.check_output(["hyprctl", "-j", "monitors"], timeout=.45))
        output = next(m for m in monitors if m["id"] == window["monitor"])
        if not unlocked():
            return
        image = snapshot(target, window)
        if title != window["title"]:
            binding = None
            page += 1
        title = window["title"]
        stamp = (title, image.size, hash(image.tobytes()))
        result = {"title": title[:120], "page": page, "size": image.size, "output": output["name"], "at": [
            window["at"][0] - output["x"], window["at"][1] - output["y"]],
            "logical": window["size"]}
        if previous != stamp:
            result["words"] = reader.words(image)
            index += 1
            previous = stamp
        result["revision"] = index
        print(json.dumps(result, ensure_ascii=True), flush=True)


if __name__ == "__main__":
    try:
        target = json.loads(sys.stdin.readline())
        if "--vision" in sys.argv:
            question = json.loads(sys.stdin.readline())
            before = current(target)
            if not unlocked():
                sys.exit(1)
            image = snapshot(target, before).convert("RGB")
            if current(target)["title"] != before["title"] or not unlocked():
                sys.exit(1)
            image.thumbnail((512, 512))
            # Inherit the anonymous frame as stdin, without writing to disk.
            with os.fdopen(os.memfd_create("aria-frame"), "w+b") as frame:
                print_data = f"{question}\n{image.width} {image.height}\n"
                frame.write(print_data.encode())
                frame.write(image.tobytes())
                frame.seek(0)
                os.dup2(frame.fileno(), 0)
                os.execv("./live-vision", ["live-vision"])
        else:
            read(target)
    except Exception:
        sys.exit(1)
