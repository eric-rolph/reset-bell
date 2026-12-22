"""Writes THIRD-PARTY-LICENSES.txt, the licenses of all software that the finished apps contain.

    python packaging/licenses.py            after a change of the dependencies
    python packaging/licenses.py --check    fails if the file is out of date
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "THIRD-PARTY-LICENSES.txt"
SHIPPED = {
    "reset-bell": ["x86_64-pc-windows-msvc", "x86_64-apple-darwin", "aarch64-apple-darwin"],
    "reset-bell-bridge": [
        "aarch64-apple-ios",
        "aarch64-linux-android",
        "armv7-linux-androideabi",
        "x86_64-linux-android",
    ],
}
KNOWN = {"MIT", "Apache-2.0", "Unicode-3.0", "BSD-3-Clause", "ISC", "Zlib", "Unlicense", "0BSD", "CDLA-Permissive-2.0"}
INTRO = """\
Reset Bell contains software by others, under the licenses below. The list covers all versions of the app; each
version contains only a part of it.

Besides the packages listed with each license, it contains the Rust standard library, copyright The Rust Project
contributors, under the MIT License or the Apache License 2.0. The Android app also contains AndroidX and Jetpack
Compose, copyright The Android Open Source Project; Kotlin, kotlinx.coroutines, kotlinx.serialization and atomicfu,
copyright JetBrains s.r.o. and contributors; and Guava ListenableFuture and JSpecify, copyright their authors, all
under the Apache License 2.0. The text of both licenses is included below.
"""
# For packages that name the MIT License but come without a copy of it.
MIT = """\
MIT License

Copyright (c) the authors of the packages above

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
"""


def cargo(*arguments):
    return subprocess.run(["cargo", *arguments], cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout


def read(path):
    data = path.read_bytes()
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        text = data.decode("latin-1")
    lines = [line.rstrip() for line in text.lstrip("\ufeff").splitlines()]
    return "\n".join(lines).strip("\n") + "\n"


def texts(package):
    terms = package["license"].replace("/", " OR ")
    unknown = set(re.findall(r"[\w.-]+", terms)) - KNOWN - {"OR", "AND", "WITH", "LLVM-exception"}
    if unknown:
        sys.exit(f"{package['name']}: is {unknown} acceptable?")
    folder = Path(package["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and re.search("licen[sc]e|copying|copyright|notice", f.name, re.I))
    # Where the MIT License is one of several to choose from, that is our choice.
    chosen = [f for f in files if re.search(r"licen[sc]e-mit", f.name, re.I)]
    if chosen and "OR" in terms and "AND" not in terms:
        files = [f for f in files if f in chosen or re.search("third|copyright|notice", f.name, re.I)]
    if not files and "MIT" not in terms:
        sys.exit(f"{package['name']}: has no license text")
    return [read(f) for f in files] or [MIT]


def generate():
    shipped = set()
    for name, targets in SHIPPED.items():
        for target in targets:
            tree = cargo("tree", "--locked", "-p", name, "--target", target, "-e", "normal", "--prefix", "none", "-f", "{p}")
            shipped |= {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    users = {}
    for package in json.loads(cargo("metadata", "--locked", "--format-version", "1"))["packages"]:
        if package["source"] and (package["name"], "v" + package["version"]) in shipped:
            line = f"  {package['name']} {package['version']} {package['repository'] or ''}".rstrip()
            for text in texts(package):
                users.setdefault(text, []).append(line)
    parts = [INTRO]
    for text, lines in sorted(users.items(), key=lambda item: (sorted(item[1]), item[0])):
        rule = "=" * 80
        parts.append("\n".join(["", rule, "Used by:", *sorted(lines), rule, "", text]))
    result = "".join(parts)
    assert "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION" in result, "the Apache License is missing"
    assert not re.search(r"<(year|copyright holders?)>", result), "a license without its copyright line"
    return result, len({line for lines in users.values() for line in lines})


text, count = generate()
if "--check" not in sys.argv:
    OUTPUT.write_text(text, encoding="utf-8", newline="\n")
elif OUTPUT.read_text(encoding="utf-8") != text:
    sys.exit("THIRD-PARTY-LICENSES.txt is out of date: run python packaging/licenses.py")
print(f"{count} packages")
