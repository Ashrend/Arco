"""Install the same reviewed assets and runtime notices on every desktop target."""
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
ASSETS = ROOT / "assets"
NOTICES = (
    "fonts/README.md", "fonts/OFL-Inter.txt", "fonts/OFL-IBMPlex.txt",
    "hud/NOTICE.txt", "skins/Arco/README.md", "skins/Arco/LICENSE",
    "skins/Arco/LICENSE.texture", "skins/Arco/Fonts/OFL-Exo.txt",
    "skins/Arco/Fonts/OFL-NotoSans.txt",
)
AGREEMENTS = (
    "user-agreement.txt", "user-agreement.en_us.txt",
    "user-agreement.ja_jp.txt", "user-agreement.zh_hk.txt",
)


def install_assets(data):
    for line in (HERE / "assets.sha256").read_text(encoding="utf-8").splitlines():
        digest, name = line.split(maxsplit=1)
        path = ASSETS / name
        if not path.resolve().is_relative_to(ASSETS) or path.is_symlink():
            raise ValueError(f"Expected a bundled asset: {name}")
        contents = path.read_bytes()
        if hashlib.sha256(contents).hexdigest() != digest:
            raise ValueError(f"Asset differs from the release manifest: {name}")
        (data / name).parent.mkdir(parents=True, exist_ok=True)
        (data / name).write_bytes(contents)
    for name in NOTICES + AGREEMENTS:
        (data / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ASSETS / name, data / name)


def cargo(*args):
    return subprocess.check_output(["cargo", *args], cwd=ROOT, encoding="utf-8")


def license_files(package):
    root = Path(package["manifest_path"]).parent
    files = {p for p in root.iterdir() if p.is_file() and
             re.match(r"^(LICENSE|LICENCE|COPYING|NOTICE)([.\-_]|$)", p.name, re.I)}
    if package["license_file"]:
        files.add(root / package["license_file"])
    return sorted(files)


def lua_notice(packages):
    # lua-src is a build dependency, but its Lua 5.4 C runtime is linked into Arco.
    crate, = (p for p in packages if p["name"] == "lua-src")
    header, = Path(crate["manifest_path"]).parent.glob("lua-5.4.*/lua.h")
    body = header.read_text(encoding="utf-8")
    start = body.index("* Copyright (C) 1994-")
    end = body.index("*****", start)
    return "\n".join(line.removeprefix("*").lstrip() for line in body[start:end].splitlines())


def write_notices(data, target):
    packages = json.loads(cargo("metadata", "--locked", "--format-version", "1",
                                "--filter-platform", target))["packages"]
    tree = cargo("tree", "--locked", "--package", "arco", "--target", target,
                 "--edges", "normal", "--prefix", "none", "--format", "{p}")
    used = {tuple(line.split()[:2]) for line in tree.splitlines()}
    runtime = [p for p in packages if p["source"] and (p["name"], "v" + p["version"]) in used]
    parts = [f"===== {name} =====\n{(data / name).read_text(encoding='utf-8')}" for name in NOTICES]
    parts.append("===== Lua 5.4 =====\n" + lua_notice(packages))
    # Several published crates omit workspace-level licenses. The common texts
    # below are included by other locked packages in the same distribution.
    shared = {
        "Apache-2.0": ("wgpu", "LICENSE.APACHE"),
        "MPL-2.0": ("option-ext", "LICENSE.txt"),
        "BSL-1.0": ("error-code", "LICENSE"),
    }
    roots = {p["name"]: Path(p["manifest_path"]).parent for p in runtime}
    emitted = {}
    for pkg in sorted(runtime, key=lambda p: (p["name"], p["version"])):
        name, version = pkg["name"], pkg["version"]
        key = f"{name} {version}"
        license_id = pkg["license"] or ""
        parts.append(f"===== {key} =====\n{license_id}\n{pkg['repository'] or ''}\n"
                     f"Source: https://crates.io/api/v1/crates/{name}/{version}/download")
        files = license_files(pkg)
        if not files:
            if name == "mlua-sys":
                files = [roots["mlua"] / "LICENSE"]
            elif pkg["repository"] == "https://github.com/madsmtm/objc2" or name == "dispatch":
                parts.append("Authors: " + ", ".join(pkg["authors"]))
                files = [HERE / "licenses/objc2-MIT.txt"]
            elif license_id == "CC0-1.0":
                parts.append("https://creativecommons.org/publicdomain/zero/1.0/legalcode")
            else:
                kind = "Apache-2.0" if "Apache-2.0" in license_id.split(" OR ") else license_id
                package, filename = shared[kind]
                files = [roots[package] / filename]
        for path in files:
            text = path.read_text(encoding="utf-8").strip()
            if text in emitted:
                parts.append(f"{path.name}: see {emitted[text]}")
            else:
                emitted[text] = f"{key} / {path.name}"
                parts.append(f"----- {emitted[text]} -----\n{text}")
    (data / "ThirdPartyNotices.txt").write_text("\n\n".join(parts) + "\n", encoding="utf-8")
    print(f"{target}: included notices for {len(runtime)} runtime packages and Lua 5.4")


if __name__ == "__main__":
    directory = Path(sys.argv[1])
    install_assets(directory)
    write_notices(directory, sys.argv[2])
