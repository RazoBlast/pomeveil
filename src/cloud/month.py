"""Read only the requested month's local calendar occurrences."""
from collections import defaultdict
from datetime import date, datetime, timedelta
import json
from pathlib import Path
import resource
import sys
from icalendar import Calendar
import recurring_ical_events


def local(value):
    if isinstance(value, datetime):
        if value.tzinfo is not None:
            return value.astimezone().replace(tzinfo=None)
        return value
    return datetime.combine(value, datetime.min.time())


def text(value):
    return " ".join(str(value).replace("\x00", "").split())[:256]


def month(folder, year, number):
    start = datetime(year, number, 1)
    end = (start + timedelta(days=32)).replace(day=1)
    days = defaultdict(list)
    skipped = 0
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError("Missing calendar folder")
    for path in folder.glob("*/*.ics"):
        if path.is_symlink() or path.parent.is_symlink() or not path.is_file():
            continue
        try:
            cal = Calendar.from_ical(path.read_bytes())
            events = recurring_ical_events.of(cal).between(
                start - timedelta(days=2), end + timedelta(days=2))
            for event in events:
                if event.get("STATUS") == "CANCELLED":
                    continue
                raw = event["DTSTART"].dt
                all_day = not isinstance(raw, datetime)
                begin = local(raw)
                finish = local(event["DTEND"].dt) if "DTEND" in event else begin
                if finish <= begin:
                    finish = begin + timedelta(days=1) if all_day else begin + timedelta(microseconds=1)
                current = max(start.date(), begin.date())
                while current < end.date() and local(current) < finish:
                    tomorrow = local(current) + timedelta(days=1)
                    if all_day:
                        caption = "All day"
                    else:
                        caption = begin.strftime("%H:%M") if current == begin.date() else "Continues"
                        if finish >= tomorrow:
                            caption += " – midnight"
                        elif finish - begin >= timedelta(minutes=1):
                            caption += finish.strftime(" – %H:%M")
                    days[current.day].append({
                        "sort": "" if all_day else begin.isoformat(),
                        "time": caption,
                        "title": text(event.get("SUMMARY", "")) or "Untitled event",
                        "location": text(event.get("LOCATION", "")),
                    })
                    current += timedelta(days=1)
        except Exception:
            skipped += 1
    for events in days.values():
        events.sort(key=lambda e: (e["sort"], e["title"]))
    return {"days": days, "skipped": skipped}


if __name__ == "__main__":
    resource.setrlimit(resource.RLIMIT_CPU, (30, 32))
    resource.setrlimit(resource.RLIMIT_AS, (768 * 1024**2, 768 * 1024**2))
    print(json.dumps(month(Path(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3]))))
