import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

with tempfile.TemporaryDirectory(dir="target") as tmp:
    folder = Path(tmp) / "Events"
    folder.mkdir()
    for i, body in enumerate([
        "DTSTART;VALUE=DATE:20260227\nDTEND;VALUE=DATE:20260302",
        "DTSTART:20260228T200000Z\nDTEND:20260228T211500Z\nRRULE:FREQ=DAILY;COUNT=4\nEXDATE:20260301T200000Z",
        "DTSTART:20260325T220000\nDTEND:20260326T000000",
        "DTSTART:20260331T230000\nDTEND:20260401T090000",
        "DTSTART:20260314T120000\nSTATUS:CANCELLED",
    ]):
        (folder / f"{i}.ics").write_text(
            f"BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:event-{i}\n{body}\n"
            f"SUMMARY:Test {i}\nEND:VEVENT\nEND:VCALENDAR\n")
    (folder / "bad.ics").write_text("bad data")
    result = subprocess.check_output(
        [sys.executable, "-I", "-B", "src/cloud/month.py", tmp, "2026", "3"],
        env={**os.environ, "TZ": "Asia/Kolkata"})
    report = json.loads(result)
    days = report["days"]
    assert report["skipped"] == 1, report
    assert set(days) == {"1","3","4","25","31"}, days
    assert [e["time"] for e in days["1"]] == ["All day","01:30 – 02:45"], days
    assert days["31"][0]["time"] == "23:00 – midnight"
    print("Calendar occurrences, exclusions, local time, cancellations, corrupt files and day boundaries passed.")
