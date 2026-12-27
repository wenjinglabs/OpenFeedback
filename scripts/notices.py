"""Collect release dependency notices from Cargo, the Rust toolchain and Zig."""

import argparse
from collections import defaultdict
from html import unescape
import json
from pathlib import Path
import re
import shutil
import subprocess

from release import ROOT, TARGETS

NOTICE_NAMES = ("LICENSE", "COPYING", "NOTICE", "UNLICENSE", "LICENCE", "COPYRIGHT")


def command(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8").strip()


def dependencies():
    metadata = json.loads(command("cargo", "metadata", "--locked", "--format-version", "1"))
    index = {(p["name"], p["version"]): p for p in metadata["packages"]}
    packages = set()
    for target in TARGETS.values():
        tree = command("cargo", "tree", "--locked", "--edges", "normal", "--target", target,
                       "--prefix", "none", "--format", "{p}")
        for line in tree.splitlines()[1:]:
            name, version, *_ = line.split()
            packages.add((name, version.removeprefix("v")))
    for key in sorted(packages):
        yield index[key]


def normalize(text):
    return "\n".join(line.rstrip() for line in text.strip().splitlines())


def collect(zig):
    docs = Path(command("rustc", "--print", "sysroot")) / "share/doc/rust"
    rust = (docs / "COPYRIGHT-library.html").read_text(encoding="utf-8")
    rust = unescape(re.sub(r"<[^>]*>", "", rust))
    rust = re.sub(r"\n\s*\n", "\n\n", rust)
    sections = [
        "Third-party notices for OpenFeedback",
        "Rust standard library (" + command("rustc", "--version") + ")",
        rust,
        "SQLite is in the public domain. https://sqlite.org/copyright.html",
    ]
    texts = defaultdict(list)

    def add(path, package):
        text = normalize(path.read_text(encoding="utf-8"))
        texts[text].append(package + " / " + path.name)

    for name in ("MIT", "Apache-2.0", "ISC", "BSD-2-Clause", "LLVM-exception", "Unicode-3.0"):
        add(docs / "licenses" / (name + ".txt"), "Rust standard library")
    for path, name in (("libc/musl/COPYRIGHT", "musl"), ("libunwind/LICENSE.TXT", "LLVM libunwind"),
                       ("libc/mingw/COPYING", "MinGW-w64")):
        add(zig / path, name)
    inventory = ["Rust crates from the locked release dependency trees"]
    for package in dependencies():
        label = package["name"] + " " + package["version"]
        folder = Path(package["manifest_path"]).parent
        notices = sorted(f for f in folder.iterdir()
                         if f.is_file() and f.name.upper().startswith(NOTICE_NAMES))
        if not notices or not package["license"]:
            raise RuntimeError("Review license for " + label)
        inventory.append(label + " / " + package["license"])
        for notice in notices:
            add(notice, label)
    sections.append("\n".join(inventory))
    for text, names in texts.items():
        sections.append("\n".join(names))
        sections.append(text)
    return "\n\n".join(normalize(section) for section in sections) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--zig-lib", type=Path, help="Zig lib directory containing libc")
    args = parser.parse_args()
    zig = args.zig_lib
    if not zig:
        executable = shutil.which("zig")
        if not executable:
            parser.error("Install Zig or pass --zig-lib")
        zig = Path(executable).resolve().parent / "lib"
    (ROOT / "THIRD_PARTY_NOTICES.txt").write_text(collect(zig), encoding="utf-8", newline="\n")
