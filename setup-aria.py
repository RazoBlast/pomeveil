"""Install optional CPU voice tools and selected Qwen weights into .aria."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tarfile

models = {
    "0.6B": ("unsloth", "ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a"),
    "1.7B": ("unsloth", "b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897"),
    "4B": ("Qwen", "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5"),
}
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("sizes", nargs="+", choices=models)
parser.add_argument("--vulkan", action="store_true", help="Also build Vulkan GPU support for Qwen")
args = parser.parse_args()
root = Path(__file__).resolve().parent
dest = root / ".aria"
cache = root / "target/aria"
os.umask(0o077)
dest.mkdir(exist_ok=True)
cache.mkdir(exist_ok=True, parents=True)
os.environ["TMPDIR"] = str(cache)
os.chdir(cache)


def run(*args):
    subprocess.run(args, check=True)


def fetch(url, name, digest):
    path = Path(name)
    if not path.exists():
        run("curl", "-q", "--fail", "--location", "--proto", "=https", "--retry", "2",
            "--output", name + ".part", url)
        path = Path(name + ".part")
    with path.open("rb") as data:
        if hashlib.file_digest(data, "sha256").hexdigest() != digest:
            raise SystemExit(f"Checksum failed for {path}")
    path.replace(name)
    return Path(name)


def unpack(path, folder):
    with tarfile.open(path) as archive:
        archive.extractall(folder, filter="data")


source = fetch("https://codeload.github.com/ggml-org/llama.cpp/tar.gz/refs/tags/b6500",
               "llama.tar.gz", "f2a188b194f25178460eecda7a7619b34d0b53421588faa2e6f0287a96674f28")
unpack(source, cache)
run("cmake", "-S", "llama.cpp-b6500", "-B", "build", "-G", "Ninja", "-DGGML_NATIVE=ON",
    "-DGGML_CUDA=OFF", "-DLLAMA_CURL=OFF", "-DCMAKE_BUILD_TYPE=Release",
    "-DLLAMA_BUILD_TESTS=OFF", "-DBUILD_SHARED_LIBS=OFF")
run("cmake", "--build", "build", "--target", "llama-cli", "-j4")
shutil.copy2("build/bin/llama-cli", dest)
if args.vulkan:
    headers = fetch("https://codeload.github.com/KhronosGroup/Vulkan-Headers/tar.gz/refs/tags/v1.4.321",
                    "vk.tar.gz", "7c1874f9186d9e7d5245e279cdccaa77a66ed8f52871b428630aeb771dc7623c")
    unpack(headers, cache)
    run("cmake", "-S", "llama.cpp-b6500", "-B", "build-vulkan", "-G", "Ninja", "-DGGML_VULKAN=ON",
        f"-DVulkan_INCLUDE_DIR={cache}/Vulkan-Headers-1.4.321/include",
        "-DGGML_CUDA=OFF", "-DLLAMA_CURL=OFF", "-DCMAKE_BUILD_TYPE=Release",
        "-DLLAMA_BUILD_TESTS=OFF", "-DBUILD_SHARED_LIBS=OFF")
    run("cmake", "--build", "build-vulkan", "--target", "llama-cli", "-j4")
    shutil.copy2("build-vulkan/bin/llama-cli", dest/"llama-vulkan")
sherpa = "sherpa-onnx-v1.12.20-linux-x64-shared"
asr = "sherpa-onnx-v2.0.4-linux-x64-shared"
for tag, name, digest in [
    ("v2.0.4", asr, "941e4d2617bd6cc7a57c0b5db13d1066cecaf1972c500e885bbfd754d441f4d0"),
    ("kws-models", "sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01", "f170013b4716e41b62b9bfd809687c207cef798ef9bc6534d524e17af9b6561a"),
    ("asr-models", "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8", "45894326b0394a80b928be7f80dad937e94275acd0ebbd8de356c95f4d539f9d"),
    ("v1.12.20", sherpa, "13a2c502f5ef373f514a5fc5c5ad03cc0798dcb564a6f8cbd54f8f6ce9e47462"),
    ("tts-models", "kokoro-multi-lang-v1_0", "554078e536e7f426be00f3bda601307dbc26b3baa3607af962abe61fe167c25c"),
    ("tts-models", "kokoro-en-v0_19", "912804855a04745fa77a30be545b3f9a5d15c4d66db00b88cbcd4921df605ac7"),
    ("asr-models", "sherpa-onnx-whisper-distil-large-v3.5", "ec874c7346d24ef8063e05430ede616d66d80a410360283099d0bdf659187b1d"),
]:
    filename = name + ".tar.bz2"
    archive = fetch(f"https://github.com/k2-fsa/sherpa-onnx/releases/download/{tag}/{filename}",
                    filename, digest)
    unpack(archive, dest)
vad = fetch("https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
            "silero_vad.onnx", "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6")
shutil.copy2(vad, dest)
run("cc", "-O2", root / "src/aria/wake.c", "-I", dest/sherpa/"include", "-L", dest/sherpa/"lib",
    f"-Wl,-rpath,$ORIGIN/{sherpa}/lib", "-lsherpa-onnx-c-api", "-o", dest/"wake-aria")
run("cc", "-O2", root / "src/aria/listen.c", "-I", dest/asr/"include", "-L", dest/asr/"lib",
    f"-Wl,-rpath,$ORIGIN/{asr}/lib", "-lsherpa-onnx-c-api", "-o", dest/"listen-aria")
run("cc", "-O2", root / "src/aria/voice.c", "-I", dest/sherpa/"include", "-L", dest/sherpa/"lib",
    f"-Wl,-rpath,$ORIGIN/{sherpa}/lib", "-lsherpa-onnx-c-api", "-o", dest/"voice")
run("cc", "-O2", root / "src/aria/voice-hq.c", "-I", dest/sherpa/"include", "-L", dest/sherpa/"lib",
    f"-Wl,-rpath,$ORIGIN/{sherpa}/lib", "-lsherpa-onnx-c-api", "-o", dest/"voice-hq")
for size in args.sizes:
    owner, digest = models[size]
    name = f"Qwen3-{size}-Q4_K_M.gguf"
    if (dest/name).exists():
        with (dest/name).open("rb") as data:
            if hashlib.file_digest(data, "sha256").hexdigest() == digest:
                continue
    fetch(f"https://huggingface.co/{owner}/Qwen3-{size}-GGUF/resolve/main/{name}",
          name, digest).replace(dest/name)
print("Aria ready in", dest)
