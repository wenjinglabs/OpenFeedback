"""Build the Rust release and pack only the binary and the three public documents."""

import argparse
import gzip
import hashlib
import io
import os
from pathlib import Path
import subprocess
import tarfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
TARGETS = {
    "windows-amd64": "x86_64-pc-windows-msvc",
    "windows-arm64": "aarch64-pc-windows-gnullvm",
    "linux-amd64": "x86_64-unknown-linux-musl",
    "linux-arm64": "aarch64-unknown-linux-musl",
    "darwin-amd64": "x86_64-apple-darwin",
    "darwin-arm64": "aarch64-apple-darwin",
}
DOCS = ("LICENSE", "THIRD_PARTY_NOTICES.txt", "QUICKSTART.md")


def build(triple, directory):
    # Remap the repository, registry and user directories before embedding paths.
    paths = [(ROOT, "/openfeedback"), (Path.home(), "/build")]
    if "CARGO_HOME" in os.environ:
        paths.insert(1, (Path(os.environ["CARGO_HOME"]), "/cargo"))
    flags = []
    for path, replacement in paths:
        for prefix in dict.fromkeys((str(path), path.as_posix())):
            flags.append(f"--remap-path-prefix={prefix}={replacement}")
    native = triple.endswith("-msvc")
    if native:
        flags.extend(("-C", "target-feature=+crt-static"))
    env = os.environ.copy()
    env.pop("RUSTFLAGS", None)
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    subprocess.run(
        ["cargo", "build" if native else "zigbuild", "--locked", "--release",
         "--target", triple, "--target-dir", directory],
        cwd=ROOT, env=env, check=True,
    )


def archive(target, binary, dest):
    windows = target.startswith("windows-")
    package = dest / ("openfeedback-" + target + (".zip" if windows else ".tar.gz"))
    entries = [binary, *(ROOT / name for name in DOCS)]
    raw = binary.read_bytes()
    if b"OpenFeedback" not in raw or b"/api/admin/channels" not in raw:
        raise ValueError(f"Unexpected executable for {target}")
    if any(p in raw.lower() for p in (b"c:\\users\\", b"c:/users/", b"/users/", b"/home/")):
        raise ValueError(f"Check embedded paths for {target}")
    if windows:
        with zipfile.ZipFile(package, "w") as z:
            for entry in entries:
                info = zipfile.ZipInfo(entry.name)
                info.create_system = 0
                z.writestr(info, entry.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)
    else:
        with package.open("wb") as file, gzip.GzipFile(
            filename="", mode="wb", fileobj=file, mtime=0
        ) as compressed, tarfile.open(fileobj=compressed, mode="w") as tar:
            for entry in entries:
                content = entry.read_bytes()
                info = tarfile.TarInfo(entry.name)
                info.mode = 0o755 if entry == binary else 0o644
                info.size = len(content)
                tar.addfile(info, io.BytesIO(content))
    print(package.name, flush=True)
    return hashlib.sha256(package.read_bytes()).hexdigest() + "  " + package.name


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prebuilt-dir", type=Path, help="Package existing <triple>/release binaries")
    args = parser.parse_args()
    directory = args.prebuilt_dir or ROOT / "target" / "portable"
    dest = ROOT / "dist"
    dest.mkdir(exist_ok=True)
    sums = []
    for target, triple in TARGETS.items():
        if not args.prebuilt_dir:
            build(triple, directory)
        exe = "openfeedback.exe" if target.startswith("windows-") else "openfeedback"
        sums.append(archive(target, directory / triple / "release" / exe, dest))
    (dest / "SHA256SUMS").write_text("\n".join(sums) + "\n", encoding="ascii", newline="\n")


if __name__ == "__main__":
    main()
