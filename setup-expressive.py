"""Optional local expressive speech for NVIDIA GPUs. Requires uv and curl."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess as sp

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--with-presets", action="store_true", help="Also install CustomVoice for named speakers")
args = parser.parse_args()

REVISION = "0c0e3051f131929182e2c023b9537f8b1c68adfe"
FILES = {
    "config.json": "17a07f527a1c25ea30b4e023a184482a23d3e279d697b1dc81b1bde498d29cf9",
    "generation_config.json": "f1b90b4513f3b34c62851049e2492d7b4c5940daf1276f89c82b8ef04127f3aa",
    "merges.txt": "599bab54075088774b1733fde865d5bd747cbcc7a547c5bc12610e874e26f5e3",
    "model.safetensors": "38b1d5971bdbd982b561cccec982669a53b0537c3cf5e9bd4778ed07bb2f5137",
    "preprocessor_config.json": "efdde1022ea9d76928bf7a9cd53139138f5ba2e466e837f08f6105ab1af1c119",
    "speech_tokenizer/config.json": "ee65bb901c876664ab8707c487157aa1a6ee57c65969b28fb5ec9dc211e68167",
    "speech_tokenizer/configuration.json": "6bc26d64eb5024b4d1dab5a52371958b429256d6c9d59787f1f5294a54e0cebd",
    "speech_tokenizer/model.safetensors": "836b7b357f5ea43e889936a3709af68dfe3751881acefe4ecf0dbd30ba571258",
    "speech_tokenizer/preprocessor_config.json": "fcb3805e597e786d4067706e602f6688524640f8d3396790e2e09b5942fcbdfb",
    "tokenizer_config.json": "dc3c31c3bdaedd5016382bb3cbe07323026775ad51f5a4fb564505992ae4a670",
    "vocab.json": "ca10d7e9fb3ed18575dd1e277a2579c16d108e32f27439684afa0e10b1440910"
}
ROOT = Path(__file__).resolve().parent
DEST = ROOT / ".aria"
ENV = DEST / "expressive"
os.umask(0o077)
os.environ["UV_PYTHON_INSTALL_DIR"] = str(DEST / "python")
os.environ["UV_CACHE_DIR"] = str(ROOT / "target" / "uv")
if not (ENV / "bin/python").exists():
    sp.run(["uv", "venv", "--python", "3.12", ENV], check=True)
sp.run(["uv", "pip", "install", "--python", ENV / "bin/python", "torch==2.8.0",
        "torchaudio==2.8.0", "qwen-tts==0.1.1", "faster-qwen3-tts==0.3.0", "--torch-backend=cu128"], check=True)
DESIGN_FILES = dict(FILES)
DESIGN_FILES.update({
    "config.json": "aecd2cc4c1fe9edef1cb7ca7c401685a43879ad43f3f9e883f1c6760b61731e0",
    "model.safetensors": "391e8db219f292c515297cdceeb43e4eae67cdde35fa57e79a6a8a532fca0522"
})
for variant, directory, revision, files in [
    ("CustomVoice", "qwen-voice", REVISION, FILES),
    ("VoiceDesign", "qwen-design", "5ecdb67327fd37bb2e042aab12ff7391903235d3", DESIGN_FILES),
]:
    if variant == "CustomVoice" and not args.with_presets:
        continue
    for name, digest in files.items():
        path = DEST / directory / name
        path.parent.mkdir(parents=True, exist_ok=True)
        temp = path if path.exists() else Path(str(path) + ".part")
        if temp != path:
            url = f"https://huggingface.co/Qwen/Qwen3-TTS-12Hz-1.7B-{variant}/resolve/{revision}/{name}"
            sp.run(["curl", "-q", "-fL", "--retry", "3", "--proto", "=https", "-o", temp, url], check=True)
        with temp.open("rb") as handle:
            if hashlib.file_digest(handle, "sha256").hexdigest() != digest:
                raise SystemExit(f"Checksum failed for {name}")
        if temp != path:
            temp.replace(path)
print("Expressive voice installed. Restart Pomeveil to enable voice previews.")
