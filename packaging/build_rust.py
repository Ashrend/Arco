"""Build the desktop executable and discard the temporary Cargo artifacts."""

import argparse
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory


ROOT = Path(__file__).resolve().parents[1]


def build(target, destination):
    windows = target.endswith("-pc-windows-msvc")
    with TemporaryDirectory(prefix="arco-rust-") as directory:
        command = ["cargo", "build", "--locked", "--release", "--package", "arco",
                   "--target", target, "--target-dir", directory]
        if windows:
            # Apply the static CRT flags only to target code, not host build scripts.
            command.extend(["--config", f"target.{target}.rustflags=['-C','target-feature=+crt-static']"])
        env = {**os.environ, "CARGO_BUILD_BUILD_DIR": directory}
        subprocess.run(command, cwd=ROOT, env=env, check=True)

        executable = "arco.exe" if windows else "arco"
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(Path(directory) / target / "release" / executable, destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target")
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    try:
        build(args.target, args.destination)
    except subprocess.CalledProcessError as error:
        raise SystemExit(error.returncode)
