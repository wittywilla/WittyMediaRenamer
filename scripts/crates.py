#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
"""Writes licenses/RUST-CRATES.txt: every Rust crate the program is built from, with its license texts.

    python3 scripts/crates.py            write it again (after Cargo.lock changed)
    python3 scripts/crates.py --check    only say whether it is up to date

It needs cargo and nothing else. The texts come from the crates' own sources, which cargo keeps on this computer.
"""

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "licenses" / "RUST-CRATES.txt"

# The systems a download is made for. A crate only another system needs isn't in any of them.
TARGETS = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "i686-unknown-linux-gnu",
    "armv7-unknown-linux-gnueabihf",
    "x86_64-unknown-freebsd",
]
RULE = "=" * 100

MIT = """MIT License

Copyright (c) {who}

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""

LICENSE_NAME = re.compile(r"(?i)^(licen[sc]e|copying|copyright|unlicense|notice|ofl|ufl|patents)([-_. ].*)?$|licen[sc]e.*\.(txt|md)$")
CODE = {".rs", ".py", ".toml", ".json", ".c", ".h", ".sh", ".yml", ".html", ".js"}


def cargo(*args, offline=False):
    cmd = ["cargo", *args] + (["--offline"] if offline else [])
    done = subprocess.run(cmd, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if done.returncode:
        sys.exit("cargo said:\n" + done.stderr.decode("utf-8", "replace"))
    return done.stdout


def shipped(offline):
    """The crates in the program on any of the systems. Not those that only build or test it."""
    found = {}
    for target in TARGETS:
        meta = json.loads(cargo("metadata", "--locked", "--format-version", "1", "--filter-platform", target, offline=offline))
        packages = {p["id"]: p for p in meta["packages"]}
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
        todo, seen = list(meta["workspace_members"]), set()
        while todo:
            at = todo.pop()
            if at in seen:
                continue
            seen.add(at)
            if packages[at]["source"]:
                found[at] = packages[at]
            # A macro runs while the program is built. What it needs isn't in the program, but it stays in the list.
            for d in nodes[at]["deps"]:
                if any(k["kind"] is None for k in d["dep_kinds"]):
                    todo.append(d["pkg"])
    return sorted(found.values(), key=lambda p: (p["name"].lower(), p["version"]))


def tidy(text):
    lines = [l.rstrip() for l in text.replace("\r\n", "\n").replace("\r", "\n").replace("\f", "\n").lstrip("\ufeff").split("\n")]
    return re.sub(r"\n{4,}", "\n\n\n", "\n".join(lines)).strip("\n")


def texts_of(package):
    """The license files in a crate, those of what it carries along included."""
    top = Path(package["manifest_path"]).parent
    files = []
    for folder, dirs, names in os.walk(top):
        dirs[:] = sorted(d for d in dirs if d.lower() not in {"target", ".git", "tests", "test", "examples", "benches", "fuzz"})
        for n in sorted(names):
            if LICENSE_NAME.search(n) and Path(n).suffix.lower() not in CODE:
                files.append(Path(folder) / n)
    named = package.get("license_file")
    if named and (top / named).is_file() and top / named not in files:
        files.append(top / named)
    out = []
    for f in files:
        t = tidy(f.read_text("utf-8", "replace"))
        # A line that only points at another file is no text.
        if len(t) > 200:
            out.append((f.relative_to(top).as_posix(), t))
    return out


def standard(kind, collected):
    """A license's usual text, from a crate that has it."""
    marks = {
        "Apache-2.0": lambda t: t.lstrip().startswith("Apache License") and "END OF TERMS AND CONDITIONS" in t,
        "BSL-1.0": lambda t: t.lstrip().startswith("Boost Software License"),
        "Unlicense": lambda t: t.lstrip().startswith("This is free and unencumbered software"),
    }
    fits = sorted((t for t in collected if marks.get(kind, lambda _: False)(t)), key=lambda t: (len(t), t))
    return fits[0] if fits else None


def make(offline):
    packages = shipped(offline)
    texts, users, missing = {}, {}, []

    def add(text, who):
        key = re.sub(r"\s+", " ", text)
        texts.setdefault(key, text)
        users.setdefault(key, [])
        if who not in users[key]:
            users[key].append(who)

    bare = []
    for p in packages:
        who = f"{p['name']} {p['version']}"
        found = texts_of(p)
        for _, t in found:
            add(t, who)
        if not found:
            bare.append(p)
    collected = list(texts.values())
    for p in bare:
        who, words = f"{p['name']} {p['version']}", p["license"] or ""
        # Of several to choose from, the simplest one that is offered. MIT needs a name: the authors the crate gives.
        kind = next((k for k in ("MIT", "Apache-2.0", "BSL-1.0", "Unlicense") if re.search(rf"(?<![\w-]){re.escape(k)}(?![\w.-]*\w)", words)), None)
        if kind == "MIT":
            people = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in p["authors"]) or f"the authors of {p['name']}"
            add(MIT.format(who=people), who)
        else:
            t = standard(kind, collected)
            if t:
                add(t, who)
            else:
                missing.append(f"{who} ({words or 'no license given'})")

    order = sorted(texts, key=lambda k: (-len(users[k]), users[k][0].lower(), k))
    number = {k: i + 1 for i, k in enumerate(order)}
    by_crate = {}
    for k in order:
        for w in users[k]:
            by_crate.setdefault(w, []).append(number[k])

    out = [
        "Rust crates in WittyMediaRenamer",
        "",
        "The program is built from these open source libraries, on one system or another. Thank you to everyone who wrote",
        "them. After each name: the version, its license as the crate gives it, where its source is, and the numbers of",
        "its texts below. A few crates name a license but bring no text of it: the usual text stands for them, with the",
        "authors they name.",
        "",
        "Made by scripts/crates.py from Cargo.lock. Don't change it by hand.",
        "",
        f"{len(packages)} crates, {len(order)} texts",
        "",
    ]
    for p in packages:
        who = f"{p['name']} {p['version']}"
        link = f"https://crates.io/crates/{p['name']}/{p['version']}"
        nums = ", ".join(map(str, by_crate.get(who, []))) or "none"
        out.append(f"{who}\n    {p['license'] or 'see its text'}\n    {link}\n    texts: {nums}")
    for k in order:
        out += ["", RULE, f"Text {number[k]}, for: " + ", ".join(users[k]), RULE, "", texts[k]]
    return "\n".join(out) + "\n", missing, packages


def main():
    a = argparse.ArgumentParser(description="Writes licenses/RUST-CRATES.txt from Cargo.lock.")
    a.add_argument("--check", action="store_true", help="only say whether the file is up to date")
    a.add_argument("--offline", action="store_true", help="don't let cargo use the network")
    a.add_argument("--output", type=Path, default=OUT)
    args = a.parse_args()
    text, missing, packages = make(args.offline)
    if missing:
        sys.exit("No license text was found for:\n  " + "\n  ".join(missing))
    if args.check:
        old = args.output.read_text("utf-8") if args.output.is_file() else ""
        if old != text:
            sys.exit(f"{args.output.name} is out of date. Run: python3 scripts/crates.py")
        print(f"{args.output.name} is up to date: {len(packages)} crates")
        return
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with open(args.output, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    print(f"{args.output}: {len(packages)} crates, {len(text) // 1024} KB")


if __name__ == "__main__":
    main()
