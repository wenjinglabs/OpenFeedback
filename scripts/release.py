"""Build a portable release from the source tree and an explicit file list."""

import hashlib
import io
import os
import pathlib
import subprocess
import tarfile
import tempfile
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
TARGETS = ("windows-amd64", "windows-arm64", "linux-amd64", "linux-arm64", "darwin-amd64", "darwin-arm64")
DOCS = ("LICENSE", "THIRD_PARTY_NOTICES.txt", "QUICKSTART.md")


def build(target, output):
    system, arch = target.split("-")
    env = dict(os.environ, GOOS=system, GOARCH=arch, CGO_ENABLED="0")
    windows = system == "windows"
    name = "openfeedback.exe" if windows else "openfeedback"
    with tempfile.TemporaryDirectory() as d:
        binary = pathlib.Path(d, name)
        subprocess.run(["go", "build", "-mod=readonly", "-buildvcs=false", "-trimpath",
                        "-ldflags=-s -w", "-o", binary, "."], env=env, check=True, cwd=ROOT)
        entries = [binary, *(ROOT / doc for doc in DOCS)]
        archive = output / ("openfeedback-" + target + (".zip" if windows else ".tar.gz"))
        if windows:
            with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
                for entry in entries:
                    z.writestr(entry.name, entry.read_bytes())
        else:
            with tarfile.open(archive, "w:gz") as tar:
                for entry in entries:
                    content = entry.read_bytes()
                    info = tarfile.TarInfo(entry.name)
                    info.mode = 0o755 if entry == binary else 0o644
                    info.size = len(content)
                    tar.addfile(info, io.BytesIO(content))
        print(archive.name, flush=True)
        return hashlib.sha256(archive.read_bytes()).hexdigest() + "  " + archive.name


if __name__ == "__main__":
    dest = ROOT / "dist"
    dest.mkdir(exist_ok=True)
    sums = [build(target, dest) for target in TARGETS]
    (dest / "SHA256SUMS").write_text("\n".join(sums) + "\n", encoding="ascii", newline="\n")
