"""Local Qwen3-TTS worker. Each request is one JSON line on the parent pipe."""
import json
import os
import time
from pathlib import Path
import queue
import threading
import subprocess
import sys

DESIGN = os.getenv("ARIA_DESIGN") == "1"
PIPE = sys.stdout
sys.stdout = sys.stderr
STYLES = {
    "Adaptive": "Speak conversationally, matching the emotional meaning of the words. Use natural pauses and subtle changes of emphasis.",
    "Warm": "Speak warmly and kindly, with a gentle smile in your voice, relaxed rhythm and soft emphasis.",
    "Excited": "Sound delighted and genuinely excited, with a bright rising pitch, energetic rhythm and a lively smile.",
    "Calm": "Speak very softly, calmly and reassuringly. Slow the pace, take gentle pauses and keep your tone low.",
    "Playful": "Sound amused and playful. Give the words a light, teasing lilt and vary the rhythm.",
    "Serious": "Use a serious, composed and authoritative tone. Speak deliberately with a low, steady pitch.",
}
VOICES = {"Serena", "Vivian", "Ryan", "Aiden"}


def send(message):
    print(message, file=PIPE, flush=True)


def load():
    import torch
    from faster_qwen3_tts import FasterQwen3TTS
    if not torch.cuda.is_available():
        raise RuntimeError("CUDA unavailable")
    torch.set_num_threads(3)
    if DESIGN and os.environ.get("ARIA_QUANT", "1") == "1":
        import importlib.util
        spec = importlib.util.spec_from_file_location("quant_voice", Path(__file__).with_name("quant_voice.py"))
        quant = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(quant)
        return quant.load(str(Path("qwen-design").resolve()))
    return FasterQwen3TTS.from_pretrained(
        str(Path("qwen-design" if DESIGN else "qwen-voice").resolve()), device="cuda:0", max_seq_len=1024,
        dtype=torch.bfloat16, attn_implementation="sdpa", local_files_only=True,
    )


def generate(model, request):
    import numpy as np
    import torch
    text = request["text"].strip()
    if not text or len(text) > 320 or request["voice"] not in VOICES:
        raise ValueError("Invalid speech request")
    with torch.inference_mode():
        options = dict(text=text, language="English", chunk_size=3,
                       max_new_tokens=min(640, max(72, len(text) * 2 + 30)))
        style = STYLES[request["style"]]
        if DESIGN:
            # Reuse the same starting seed for both parts of a reply.
            torch.manual_seed(42)
            stream = model.generate_voice_design_streaming(
                **options, instruct=request["description"] + " " + style)
        else:
            stream = model.generate_custom_voice_streaming(
                **options, speaker=request["voice"], instruct=style)
        leading = True
        for wave, rate, _ in stream:
            samples = np.asarray(wave, dtype="<f4").reshape(-1)
            if rate != 24000 or not np.isfinite(samples).all():
                raise ValueError("Invalid voice output")
            if leading and len(samples):
                active = np.flatnonzero(np.abs(samples) > 0.002)
                if len(active):
                    # Retain 25 ms before the first consonant.
                    samples = samples[max(0, min(int(active[0])-600, 2880)):]
                    leading = False
            if len(samples):
                yield samples.clip(-1, 1)


class Utterance:
    """Control stays responsive even when the generator or audio device blocks."""
    def __init__(self, request):
        self.request = request
        self.stopped = threading.Event()
        self.tail = queue.Queue()
        self.player = None

    def stop(self):
        self.stopped.set()
        self.tail.put("")
        player = self.player
        if player is not None:
            player.kill()

    def pieces(self, model):
        for samples in generate(model, self.request):
            if self.stopped.is_set():
                return
            yield samples
        if self.request.get("more"):
            remaining = self.tail.get(timeout=65).strip()
            if remaining and not self.stopped.is_set():
                for samples in generate(model, dict(self.request, text=remaining)):
                    if self.stopped.is_set():
                        return
                    yield samples

    def play(self, model):
        if self.stopped.is_set():
            return
        start = time.monotonic()
        stream = self.pieces(model)
        first = next(stream, None)
        if self.stopped.is_set():
            return
        if first is None:
            raise ValueError("Empty voice output")
        if os.getenv("ARIA_TIMING"):
            print("First audio ms", round((time.monotonic()-start)*1000), flush=True)
        if sys.argv[1:] == ["--samples"]:
            import soundfile as sf
            name = "VoiceDesign" if DESIGN else self.request["voice"]
            with sf.SoundFile(f"../target/{name}-{self.request['style']}.wav",
                              mode="w", samplerate=24000, channels=1) as out:
                out.write(first)
                for samples in stream:
                    out.write(samples)
            return
        args = ["pw-play", "--raw", "--rate=24000", "--channels=1",
                "--format=f32", "--latency=35ms", "--media-role=Speech"]
        if self.request.get("sink"):
            args.append("--target=" + self.request["sink"])
        with subprocess.Popen([*args, "-"], stdin=subprocess.PIPE,
                              stdout=subprocess.DEVNULL) as player:
            self.player = player
            if self.stopped.is_set():
                player.kill()
                return
            send("PLAYING")
            player.stdin.write(first.tobytes())
            player.stdin.flush()
            for samples in stream:
                player.stdin.write(samples.tobytes())
                player.stdin.flush()
            player.stdin.close()
            if player.wait(timeout=45) and not self.stopped.is_set():
                raise RuntimeError("Audio output unavailable")


def controls(tasks):
    current = None
    try:
        # Serial requests. A cancel following DONE still belongs to the last
        # utterance and can never stop a later one.
        for raw in sys.stdin:
            message = json.loads(raw)
            if message.get("cancel"):
                if current is not None:
                    current.stop()
            elif "style" in message:
                current = Utterance(message)
                tasks.put(current)
            elif current is not None:
                current.tail.put(message["text"])
    finally:
        if current is not None:
            current.stop()
        tasks.put(None)


def main():
    model = load()
    # Capture CUDA graphs before real input. Nothing is sent to the audio device.
    warm = dict(text="Hello.", style="Adaptive", voice="Serena",
                description="A clear female American English voice.")
    for _ in generate(model, warm):
        pass
    import torch
    torch.cuda.empty_cache()
    send("READY")
    tasks = queue.Queue()
    threading.Thread(target=controls, args=(tasks,), daemon=True).start()
    while True:
        # Rust owns the idle deadline. EOF from the parent also ends this loop.
        item = tasks.get()
        if item is None:
            return
        try:
            item.play(model)
        except BrokenPipeError:
            if not item.stopped.is_set():
                raise
        finally:
            item.player = None
        torch.cuda.empty_cache()
        send("DONE")


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        print("Aria speech failed", type(exc).__name__, file=sys.stderr, flush=True)
        send("ERROR")
        if "--samples" in sys.argv:
            raise
