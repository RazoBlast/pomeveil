"""Build Aria Live helpers in .aria. No global package changes or model downloads."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess as sp

ROOT = Path(__file__).resolve().parent
SRC = ROOT / "src/aria/live"
DEST = ROOT / ".aria"
CACHE = ROOT / "target/aria-orbit"
SHERPA = "sherpa-onnx-v2.0.4-linux-x64-shared"
HEADERS = {
    "ggml-alloc.h": "d759012aa9a7ec0bc9b23a690d17bb42d56d839b2131d7ac3e65d45f764eac84",
    "ggml-backend.h": "9c6ae50c00c698b4433166dc2e938863c84245a57ab2db4c99601466d8b80482",
    "ggml-cpu.h": "316279e004cdeb8e6ef78599acb602bf79a8abdf897fed9fd1914808c1518c6e",
    "ggml-opt.h": "3586de1bc8a934b5c72339e2b6937b0641e8f149b512231e666f67de0736eea2",
    "ggml.h": "08e576b8622d7b44f1c790ff0b64caa986c557e977c350a9e9df999ecd1ac159",
    "gguf.h": "108cb431b4e2c04e1ff1f1f21a8588a019da7d1f24ceca610d0d1ff0e24769fa",
    "llama.h": "159cbe46419de02dfaafe02d65c22664a25dddfd3653148e7b9886b5ee70e457",
}


def fetch(url, path, digest):
    temp = path if path.exists() else path.with_suffix(".part")
    if temp != path:
        sp.run(["curl", "-qfsSL", "--proto", "=https", "--retry", "2", "-o", temp, url], check=True)
    with temp.open("rb") as handle:
        if hashlib.file_digest(handle, "sha256").hexdigest() != digest:
            raise SystemExit(f"Checksum mismatch for {path}")
    temp.replace(path)


def build(name, *flags):
    tmp = CACHE / ("live-" + name)
    sp.run(["c++", "-O3", "-std=c++17", "-pthread", "-Wall", "-Wextra",
            SRC / (name + ".cpp"), *flags, "-o", tmp], check=True)
    tmp.replace(DEST / tmp.name)


def audio():
    build("audio", "-I", DEST / SHERPA / "include", "-L", DEST / SHERPA / "lib",
          f"-Wl,-rpath,$ORIGIN/{SHERPA}/lib", "-lsherpa-onnx-c-api")


def chat():
    lib = DEST / "qwen35"
    if not (lib / "llama-completion").is_file():
        raise SystemExit("The optional warm chat helper requires the qwen35 llama.cpp b13722 runtime.")
    version = sp.run([lib / "llama-completion", "--version"], capture_output=True, text=True, check=True)
    if "358311e5f" not in version.stdout + version.stderr:
        raise SystemExit("Only the matching llama.cpp b13722 ABI is supported. Standard chat still works.")
    for name, digest in HEADERS.items():
        folder = "include" if name == "llama.h" else "ggml/include"
        fetch(f"https://raw.githubusercontent.com/ggml-org/llama.cpp/358311e5f/{folder}/{name}",
              CACHE / name, digest)
    (lib / "cpu").mkdir(exist_ok=True)
    for so in lib.glob("libggml-cpu-*.so"):
        link = lib / "cpu" / so.name
        if not link.exists():
            link.symlink_to("../" + so.name)
    build("chat", "-I", CACHE, "-L", lib, "-Wl,-rpath,$ORIGIN/qwen35", "-lllama", "-lggml", "-lggml-base")


def vision():
    chat()
    for name, digest in {
        "mtmd.h": "63a128f49db876604ddad2ddf74dcbba260635a0d4fe9fb45e9d65ee83014e24",
        "mtmd-helper.h": "470f495cd4e9e4202745517bcd8c659b89c780bbe387ac3893e30e73ad7415ef",
    }.items():
        fetch(f"https://raw.githubusercontent.com/ggml-org/llama.cpp/358311e5f/tools/mtmd/{name}", CACHE/name, digest)
    build("vision", "-I", CACHE, "-L", DEST/"qwen35", "-Wl,-rpath,$ORIGIN/qwen35",
          "-lmtmd", "-lllama", "-lggml", "-lggml-base")
    fetch("https://huggingface.co/unsloth/Qwen3.5-0.8B-GGUF/resolve/6ab461498e2023f6e3c1baea90a8f0fe38ab64d0/mmproj-F16.gguf",
          DEST/"vision.gguf", "56e4c6cfe73b0c82e3e82bc518d7591997e61d81f723fc41a586f4fa69ea2453")


def desktop():
    # Use local Arch package metadata, verify each hash, and extract only the needed files.
    packages = {"leptonica": ["usr/lib/libleptonica.so*", "usr/share/licenses/leptonica/*"],
                "tesseract": ["usr/lib/libtesseract.so*"],
                "tesseract-data-eng": ["usr/share/tessdata/eng.traineddata"]}
    folder = DEST / "desktop"
    folder.mkdir(exist_ok=True)
    for name, paths in packages.items():
        meta = sp.check_output(["pacman", "-Sddp", "--print-format", "%l %h", "extra/" + name], text=True)
        url, digest = meta.strip().split()
        pkg = CACHE / (name + ".pkg")
        fetch(url, pkg, digest)
        sp.run(["bsdtar", "xf", pkg, "-C", folder, *paths], check=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for part in ("audio", "chat", "desktop", "vision"):
        p.add_argument("--" + part, action="store_true")
    args = p.parse_args()
    os.umask(0o077)
    CACHE.mkdir(exist_ok=True, parents=True)
    DEST.mkdir(exist_ok=True)
    if args.audio or not any(vars(args).values()):
        audio()
    if args.chat or (not any(vars(args).values()) and (DEST / "qwen35").is_dir()):
        chat()
    if args.desktop:
        desktop()
    if args.vision:
        vision()
