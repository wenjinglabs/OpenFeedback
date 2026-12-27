"""Collect the licenses of the dependencies linked into release binaries."""

import os
from pathlib import Path
import subprocess
from release import ROOT, TARGETS


def go(*args, env=None):
    return subprocess.check_output(["go", *args], cwd=ROOT, env=env, text=True).strip()


def collect():
    modules = {}
    template = "{{with .Module}}{{if not .Main}}{{.Path}} {{.Version}} {{.Dir}}{{end}}{{end}}"
    for target in TARGETS:
        system, arch = target.split("-")
        env = dict(os.environ, GOOS=system, GOARCH=arch, CGO_ENABLED="0")
        for line in go("list", "-deps", "-f", template, ".", env=env).splitlines():
            if line.strip():
                name, version, directory = line.split(" ", 2)
                modules[name + " " + version] = Path(directory)
    texts = ["Third-party notices for OpenFeedback", "Go standard library and runtime",
             (Path(go("env", "GOROOT")) / "LICENSE").read_text(encoding="utf-8")]
    for key, folder in sorted(modules.items()):
        if not (folder / "LICENSE").exists():
            raise RuntimeError("Review license for " + key)
        for license_file in sorted(folder.glob("*LICENSE*")):
            if license_file.name == "LICENSE-LOGO":
                continue
            texts.extend([key + " / " + license_file.name, license_file.read_text(encoding="utf-8")])
    output = "\n\n".join(t.strip() for t in texts)
    return "\n".join(line.rstrip() for line in output.splitlines()) + "\n"


if __name__ == "__main__":
    (ROOT / "THIRD_PARTY_NOTICES.txt").write_text(collect(), encoding="utf-8", newline="\n")
