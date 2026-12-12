"""Compile and run the four fixed-program merges emitted by abi_languages_test."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def verify(binary):
    native = subprocess.run([binary.resolve()], capture_output=True, check=True, timeout=30)
    programs = json.loads(native.stdout)
    if set(programs) != {"cpp", "go", "python", "js"}:
        raise ValueError("Unexpected language set")
    runs = {
        "cpp": [
            ["g++", "-std=c++20", "-O3", "-Wall", "-Wextra", "-Werror", "main.cpp", "-o", "merged"],
            ["./merged"],
        ],
        "go": [["go", "run", "main.go"]],
        "python": [["python3", "-I", "-B", "-S", "main.py"]],
        "js": [["node", "main.js"]],
    }
    suffixes = {"cpp": "cpp", "go": "go", "python": "py", "js": "js"}
    checked = []
    for language, commands in runs.items():
        if not shutil.which(commands[0][0]):
            raise FileNotFoundError(commands[0][0])
        with tempfile.TemporaryDirectory(prefix="swarmos-compile-") as cwd:
            path = Path(cwd) / ("main." + suffixes[language])
            path.write_text(programs[language], encoding="utf-8", newline="\n")
            env = os.environ.copy()
            env.update(GOPROXY="off", GOTOOLCHAIN="local", GOWORK="off")
            for command in commands:
                subprocess.run(command, cwd=cwd, env=env, check=True, timeout=120)
            checked.append(language)
    return checked


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build_dir", type=Path)
    args = parser.parse_args()
    print(json.dumps({"compiled_and_ran": verify(args.build_dir / "abi_languages_test")}))
