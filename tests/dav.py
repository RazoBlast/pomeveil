"""Run with .sync-env/bin/python -B tests/dav.py and a local Radicale test binary."""
import json
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path
import requests

sys.path.insert(0, str(Path("src/cloud").resolve()))
import dav

secret = "localtest-01234"
fixtures = {
    "calendar": ("calendar", "ics", """BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//Pomeveil//Test//EN
BEGIN:VEVENT
UID:{uid}
DTSTAMP:20261212T090000Z
DTSTART:20261215T120000Z
DTEND:20261215T130000Z
SUMMARY:{title}
END:VEVENT
END:VCALENDAR
"""),
    "contacts": ("addressbook", "vcf", """BEGIN:VCARD
VERSION:3.0
UID:{uid}
FN:{title}
TEL:123
END:VCARD
"""),
}


def test_sync(folder, base):
    def send(method, path, body="", content_type="application/xml"):
        r = requests.request(method, base + path, data=body.encode(),
                             auth=("demo", secret), headers={"Content-Type": content_type}, timeout=5)
        r.raise_for_status()
        return r.text

    def sync():
        source = Path("src/cloud/dav.py").read_text()
        for host in ("caldav", "contacts"):
            source = source.replace(f"https://{host}.icloud.com/", base)
        assert "icloud.com" not in source
        result = subprocess.run(
            [sys.executable, "-I", "-B", "-c", source], check=True, capture_output=True,
            input=json.dumps({"data": str(folder), "user": "demo", "password": secret}).encode(),
        )
        assert not result.stderr and secret.encode() not in result.stdout
        return json.loads(result.stdout)

    def put(name, uid, title):
        _, ext, content = fixtures[name]
        send("PUT", f"{name}/{uid}.{ext}", content.format(uid=uid, title=title),
             "text/calendar" if ext == "ics" else "text/vcard")

    for name, (kind, ext, _) in fixtures.items():
        proto = "caldav" if ext == "ics" else "carddav"
        dav.SERVICES[name] = (proto, base, "." + ext)
        send("MKCOL", name + "/", f"""<mkcol xmlns="DAV:" xmlns:X="urn:ietf:params:xml:ns:{proto}">
            <set><prop><resourcetype><collection/><X:{kind}/></resourcetype></prop></set></mkcol>""")
        put(name, "one", "Remote")
        put(name, "two", "Spare")
    invalid = dav.run(folder, "demo", "bad-password")
    assert all(invalid[name]["status"] == "auth" for name in fixtures), invalid
    first = sync()
    root = Path(first["root"])
    for name, (_, ext, content) in fixtures.items():
        assert first[name]["status"] == "ok", first
        assert len(first[name]["items"]) == 2, first
        local = root / name / name
        path = local / ("one." + ext)
        path.write_text(path.read_text().replace("Remote", "Edited"))
        (local / ("new." + ext)).write_text(content.format(uid="new", title="Local"))
        put(name, "two", "Changed")
    folder = folder.rename(folder.with_name("pomeveil"))
    root = folder / root.name
    second = sync()
    for name, (_, ext, _) in fixtures.items():
        assert second[name]["status"] == "ok", second
        assert "Edited" in send("GET", f"{name}/one.{ext}")
        assert "Local" in send("GET", f"{name}/new.{ext}")
        local = root / name / name
        assert "Changed" in (local / ("two." + ext)).read_text()
        (local / ("new." + ext)).unlink()
        send("DELETE", f"{name}/two.{ext}")
    third = sync()
    for name, (_, ext, _) in fixtures.items():
        assert third[name]["status"] == "ok" and len(third[name]["items"]) == 1, third
        assert requests.get(base + f"{name}/new.{ext}", auth=("demo", secret)).status_code == 404
        path = root / name / name / ("one." + ext)
        path.write_text(path.read_text().replace("Edited", "Laptop"))
        put(name, "one", "Phone")
    conflict = sync()
    for name, (_, ext, _) in fixtures.items():
        assert conflict[name]["status"] == "conflict", conflict
        assert conflict[name]["conflicts"] == [f"one.{ext}"], conflict
        assert "Phone" in send("GET", f"{name}/one.{ext}")
        assert "Laptop" in (root / name / name / ("one." + ext)).read_text()
    for path in root.rglob("*"):
        if path.is_file():
            assert secret.encode() not in path.read_bytes()
    print("CalDAV and CardDAV passed discovery, download, upload, edits, deletions and conflict checks.")


with tempfile.TemporaryDirectory(dir="target") as tmp:
    root = Path(tmp).resolve()
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    (root / "passwd").write_text("demo:" + secret + "\n")
    config = root / "config"
    config.write_text(f"""[server]
hosts = 127.0.0.1:{port}
[auth]
type = htpasswd
htpasswd_filename = {root}/passwd
htpasswd_encryption = plain
delay = 0
[storage]
filesystem_folder = {root}/server
[logging]
level = error
""")
    server = subprocess.Popen(["target/sync-test/bin/radicale", "-C", config])
    try:
        for _ in range(100):
            if server.poll() is not None:
                raise RuntimeError("Test server startup failed")
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=1):
                    break
            except OSError:
                time.sleep(.05)
        test_sync(root / "client", f"http://127.0.0.1:{port}/demo/")
    finally:
        server.terminate()
        server.wait(timeout=10)
