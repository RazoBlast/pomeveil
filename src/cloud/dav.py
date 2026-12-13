"""Pomeveil's private DAV worker. Requests and results travel over pipes."""
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

from icalendar import Calendar
import vobject

SERVICES = {
    "calendar": ("caldav", "https://caldav.icloud.com/", ".ics"),
    "contacts": ("carddav", "https://contacts.icloud.com/", ".vcf"),
}


def reason(log):
    for fragment, code in (
        ("changed on both sides", "conflict"), ("same UID", "duplicate"),
        ("completely emptied", "empty"), ("401", "auth"), ("Unauthorized", "auth"),
        ("403", "denied"), ("Forbidden", "denied"), ("certificate", "tls"),
    ):
        if fragment in log:
            return code
    return "network"


def transfer(root, name, user, password, service, conflicts):
    protocol, url, suffix = service
    folder = root / name
    folder.mkdir(exist_ok=True)
    if folder.is_symlink() or any(p.is_symlink() for pattern in ("*", "*/*") for p in folder.glob(pattern)):
        return "unsafe"
    quote = json.dumps
    config = f"""
[general]
status_path = {quote(str(root / ".status"))}
[pair {name}]
a = "cloud"
b = "local"
collections = ["from a"]
implicit = "create"
[storage cloud]
type = "{protocol}"
url = {quote(url)}
username = {quote(user)}
password = {quote(password)}
[storage local]
type = "filesystem"
path = {quote(str(folder))}
fileext = "{suffix}"
"""
    with os.fdopen(os.memfd_create("pomeveil-dav"), "wb") as cfg:
        cfg.write(config.encode())
        cfg.flush()
        for args in (["discover", "--no-list"], ["sync"]):
            try:
                result = subprocess.run(
                    [sys.executable, "-I", "-c", "from vdirsyncer.cli import app;app()",
                     "-c", f"/proc/self/fd/{cfg.fileno()}", *args],
                    pass_fds=(cfg.fileno(),), stdin=subprocess.DEVNULL,
                    capture_output=True, timeout=300,
                )
            except subprocess.TimeoutExpired:
                return "timeout"
            log = result.stderr.decode(errors="replace")
            if result.returncode or "error:" in log.lower():
                if "changed on both sides" in log:
                    for line in log.splitlines():
                        if "Item href on side B:" in line:
                            conflicts.append(clean(Path(line.split("Item href on side B:")[-1].strip()).name))
                return reason(log)
    return "ok" if any(p.is_dir() for p in folder.iterdir()) else "none"


def clean(value):
    return " ".join(str(value).replace("\x00", "").split())[:256]


def preview(path):
    if path.suffix == ".ics":
        calendar = Calendar.from_ical(path.read_bytes())
        item = next(c for c in calendar.walk() if c.name in ("VEVENT", "VTODO", "VJOURNAL"))
        start = item.get("DTSTART", item.get("DUE"))
        when = start.dt.isoformat().replace("T", " ") if start else ""
        if "RRULE" in item:
            when += " · recurring"
        return [clean(item.get("SUMMARY", "Untitled")), clean(when), path.parent.name]
    card = vobject.readOne(path.read_text(encoding="utf-8"))
    details = [clean(e.value) for k in ("tel", "email") for e in card.contents.get(k, [])]
    return [clean(card.fn.value), " · ".join(details), path.parent.name]


def run(data, user, password):
    os.umask(0o077)
    root = Path(data) / hashlib.sha256(user.strip().lower().encode()).hexdigest()
    root.mkdir(parents=True, exist_ok=True)
    if root.is_symlink():
        raise ValueError()
    result = {"root": str(root)}
    with (root / ".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        for name, service in SERVICES.items():
            conflicts = []
            status = transfer(root, name, user, password, service, conflicts)
            items = []
            files = (root / name).glob("*/*" + service[2]) if status in {"ok", "duplicate", "empty", "conflict"} else []
            for path in files:
                if path.is_symlink() or path.parent.is_symlink() or not path.is_file():
                    continue
                try:
                    items.append(preview(path))
                except Exception:
                    items.append(["Preview unavailable", path.name, path.parent.name])
            items.sort(key=lambda row: row[1] if name == "calendar" else row[0].casefold())
            result[name] = {"status": status, "items": items, "conflicts": conflicts}
    return result


if __name__ == "__main__":
    try:
        print(json.dumps(run(**json.load(sys.stdin))))
    except Exception:
        sys.exit(1)
