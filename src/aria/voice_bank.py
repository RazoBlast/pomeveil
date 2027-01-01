"""Generate only built-in lines locally. No conversation or microphone input."""
import hashlib
import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
RUNTIME = ROOT / ".aria"
SETTINGS = Path(os.environ.get("XDG_DATA_HOME", Path.home()/".local/share"))/"pomeveil"
DEFAULT = "A young adult female voice with clear American English, soft and smooth midrange, a natural conversational cadence."
PHRASES = [
    "Opening Firefox.", "Opening in Firefox.", "Opening YouTube.", "Done.",
    "What would you like me to do?", "I couldn't find that.",
    "Hi. How can I help?", "You're welcome.", "I'm here.", "Good morning.",
    "Good evening.", "Screen access is off. Choose a source in Settings → Aria → Screen access.",
    "No iPhone track available.", "iPhone battery unavailable.",
    "Playback command queued.", "That playback control is unavailable.",
    "Already playing.", "Already paused.", "Laptop battery is at 100%, full.",
    "Which city? Try “Weather in Paris”.", "Opened the search in your browser.",
    "I couldn’t verify current weather for that city.",
    *[f"It’s {day}." for day in "Monday Tuesday Wednesday Thursday Friday Saturday Sunday".split()]
]
# Separate evaluation prompts are never used to estimate the compact voice.
TRAIN = [
    "The blue notebook is on the second shelf.",
    "Your next meeting starts at ten. You have time for breakfast.",
    "You can open the settings panel from the top right corner.",
    "The afternoon forecast calls for clear skies and a light breeze.",
    "Would you like to try a different search?",
    "I found three files in the downloads folder.",
]
TEST = [
    "There are twenty minutes left before your call.",
    "Press the green button to save your changes.",
    "Should I check the weather for tomorrow?",
]
def setting(name, default):
    path = SETTINGS / ("aria-" + name)
    return (path.read_text() if path.exists() else "") or default


def digest(s):
    return hashlib.sha256(s.encode()).hexdigest()


def profile():
    desc, style = setting("description", DEFAULT), setting("expression", "Adaptive")
    mode = "bf16" if setting("quant", "on") == "off" else "int4"
    return digest("\0".join(["aria-v1", mode, desc, style])), desc, style


def generate():
    os.umask(0o077)
    os.chdir(RUNTIME)
    os.environ.update(ARIA_DESIGN="1", HF_HUB_OFFLINE="1", OMP_NUM_THREADS="3",
                      ARIA_QUANT="0" if setting("quant", "on") == "off" else "1")
    sys.path.insert(0,str(Path(__file__).resolve().parent))
    import expressive as voice
    import numpy as np
    key, desc, style = profile()
    folder = RUNTIME / "replies" / key
    training = ROOT / "target" / "voice-study" / key
    folder.mkdir(parents=True, exist_ok=True)
    training.mkdir(parents=True, exist_ok=True)
    model = None
    for n, text in enumerate(PHRASES+TRAIN+TEST):
        path = (folder if text in PHRASES else training) / (digest(text)+".pcm")
        if path.exists():
            continue
        if model is None:
            model = voice.load()
        req = dict(text=text, description=desc, style=style, voice="Serena")
        wave = np.concatenate(list(voice.generate(model,req)))
        if not 4800 <= len(wave) <= 240000 or np.max(np.abs(wave)) < 0.01:
            raise ValueError("Unexpected audio for line %d" % n)
        temp = path.with_suffix(".part")
        temp.write_bytes(wave.astype("<f4").tobytes())
        temp.replace(path)
        print(n, round(len(wave)/24000,2), file=voice.PIPE, flush=True)


if __name__ == "__main__":
    generate()
