"""Build the private, replaceable FFmpeg library for the native desktop target."""
import argparse
import hashlib
import os
from pathlib import Path
import platform
import shlex
import shutil
import subprocess
import sys
import tarfile
import urllib.request
import zipfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BUILD = ROOT / "target/media"
VERSION = "8.1.4"
SRC = BUILD / f"ffmpeg-{VERSION}"
ARCHIVE = BUILD / f"ffmpeg-{VERSION}.tar.xz"
DIGEST = "8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac"
CONFIG = [
    "--disable-everything", "--disable-autodetect", "--disable-network",
    "--disable-programs", "--disable-doc", "--disable-debug", "--disable-avdevice",
    "--disable-avfilter", "--disable-swresample", "--disable-swscale", "--enable-pic",
    "--enable-demuxer=mov,matroska,avi",
    "--enable-parser=h264,hevc,vp8,vp9,mpeg4video,mjpeg",
    "--enable-decoder=h264,hevc,vp8,vp9,mpeg4,mjpeg",
]
LIBS = [f"libav{lib}/libav{lib}.a" for lib in ("format", "codec", "util")]
WINDOWS = sys.platform == "win32"
MAC = sys.platform == "darwin"
LIB = "arco_video.dll" if WINDOWS else "libarco_video.dylib" if MAC else "libarco_video.so"


def fetch(path, url, sha256):
    if not path.is_file():
        print(f"Downloading {url}", flush=True)
        with urllib.request.urlopen(url, timeout=120) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != sha256:
            raise RuntimeError(f"Invalid checksum for {url}")
        path.write_bytes(data)
    if hashlib.sha256(path.read_bytes()).hexdigest() != sha256:
        raise RuntimeError(f"Invalid checksum for {path}")


def windows_tools():
    # Git Bash supplies the MSYS runtime. A native MinGW make cannot interpret
    # FFmpeg's POSIX makefiles. Keep auxiliary tools out of the release archive.
    os.environ.setdefault("MSYSTEM", "MINGW64")
    tools = BUILD / "tools"
    tools.mkdir(exist_ok=True)
    shell = Path(subprocess.check_output(
        ["sh", "-c", "cygpath -w /usr/bin"], text=True).strip())
    make = subprocess.run(["make", "--version"], capture_output=True, text=True, check=False) if shutil.which("make") else None
    if not make or not any(s in make.stdout for s in ("cygwin", "msys")):
        package = "make-4.4.1-3-x86_64.pkg.tar.zst"
        fetch(tools / package, "https://repo.msys2.org/msys/x86_64/" + package,
              "af0bdba17f06fe037f0194069adaa31a8fe45f1a11381501896aea1fae37bd5d")
        subprocess.run(["tar", "-xf", package, "usr/bin/make.exe"], cwd=tools, check=True)
        for dll in ("msys-2.0.dll", "msys-intl-8.dll", "msys-iconv-2.dll"):
            shutil.copyfile(shell / dll, tools / "usr/bin" / dll)
    if not shutil.which("nasm"):
        nasm = "nasm-3.02-win64.zip"
        fetch(tools / nasm, "https://www.nasm.us/pub/nasm/releasebuilds/3.02/win64/" + nasm,
              "161d0bfaff53c2f9e9f3e69fd0672323ebabafd1268976a5cec11be92a19aee7")
        with zipfile.ZipFile(tools / nasm) as archive:
            archive.extract("nasm-3.02/nasm.exe", tools)
    os.environ["PATH"] = os.pathsep.join([str(tools / "usr/bin"), str(tools / "nasm-3.02"),
                                           str(shell), os.environ["PATH"]])


def build():
    BUILD.mkdir(parents=True, exist_ok=True)
    fetch(ARCHIVE, "https://ffmpeg.org/releases/" + ARCHIVE.name, DIGEST)
    if not (SRC / "configure").is_file():
        with tarfile.open(ARCHIVE) as tar:
            tar.extractall(BUILD, filter="data")
    cc = os.environ.get("CC", "gcc" if WINDOWS else "cc")
    options = CONFIG + ["--cc=" + cc]
    config = SRC / "ffbuild/config.mak"
    configured = next((shlex.split(line.partition("=")[2]) for line in
                       config.read_text().splitlines() if line.startswith("FFMPEG_CONFIGURATION=")), []) if config.exists() else []
    if configured != options or not all((SRC / lib).is_file() for lib in LIBS):
        if WINDOWS:
            windows_tools()
        def run(args):
            if WINDOWS:
                args = ["sh", "-c", 'export PATH="/usr/bin:$PATH"; exec "$@"', "arco", *args]
            subprocess.run(args, cwd=SRC, check=True)
        if configured != options:
            run(["./configure", *options])
        run(["make", f"-j{min(8, os.cpu_count() or 2)}", *LIBS])

    flags = ["-std=c17", "-O3", "-Wall", "-Wextra", "-fvisibility=hidden", "-I."]
    if WINDOWS:
        flags += ["-shared", "-static", "-s"]
        extra = ["-lole32", "-luser32", "-lbcrypt", "-latomic", "-lm"]
    elif MAC:
        flags += ["-dynamiclib", "-fPIC", "-Wl,-dead_strip", "-Wl,-install_name,@rpath/" + LIB]
        extra = ["-lm", "-lpthread", "-liconv", "-framework", "CoreFoundation"]
    else:
        flags += ["-shared", "-fPIC", "-Wl,--exclude-libs,ALL", "-Wl,-z,defs", "-s"]
        extra = ["-lm", "-lpthread", "-latomic"]
    subprocess.run([cc, *flags, str(HERE / "arco_video.c"), *LIBS, *extra, "-o", str(BUILD / LIB)],
                   cwd=SRC, check=True)
    print(f"{platform.machine()} {BUILD / LIB} ({(BUILD / LIB).stat().st_size} bytes)")


def install(data, source_dir):
    # Ship source as a separate release asset next to the binary package.
    target = data / "media"
    target.mkdir(parents=True, exist_ok=True)
    destination = data.parents[1] / "Frameworks" if MAC else target
    destination.mkdir(parents=True, exist_ok=True)
    shutil.copy2(BUILD / LIB, destination / LIB)
    shutil.copy2(SRC / "COPYING.LGPLv2.1", target / "COPYING.LGPLv2.1")
    shutil.copy2(SRC / "LICENSE.md", target / "FFmpeg-LICENSE.md")
    name = f"Arco-media-source-{VERSION}.zip"
    notes = (
        f"Arco uses FFmpeg {VERSION} (https://ffmpeg.org/) and the Arco video bridge under "
        f"LGPL-2.1-or-later. See media/COPYING.LGPLv2.1 and media/FFmpeg-LICENSE.md.\n"
        f"Obtain {name} alongside this release. FFmpeg source SHA-256 {DIGEST}.\n"
        "Unpack it and run python3 packaging/media/build.py with a C17 compiler, GNU make, "
        "a POSIX shell and NASM on x86. Windows uses MinGW-w64, Git Bash and Python.\n"
        f"Replace {LIB} in this distribution with the rebuilt version. "
        "On macOS replace it in Contents/Frameworks and re-sign the app locally.\n"
    )
    (target / "NOTICE.txt").write_text(notes, encoding="utf-8")
    with (data / "ThirdPartyNotices.txt").open("a", encoding="utf-8") as stream:
        stream.write("\n" + notes)
    source_dir.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(source_dir / name, "w") as bundle:
        for path in (ARCHIVE, HERE / "arco_video.c", HERE / "build.py", HERE / "fixtures.py"):
            bundle.write(path, path.relative_to(ROOT).as_posix())
        bundle.writestr("README.txt", notes)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--install", type=Path, help="Arco_Data directory")
    parser.add_argument("--source-dir", type=Path, help="release directory for the source archive")
    args = parser.parse_args()
    build()
    if args.install:
        install(args.install.resolve(), (args.source_dir or ROOT / "dist").resolve())
