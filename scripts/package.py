#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
"""Makes the portable folder and its archive: the program, tools/, licenses/ and the texts that go with them.

    python3 scripts/package.py --tools ~/wmr-tools/macos-arm64
    python3 scripts/package.py --without ffmpeg --without handbrake --without vlc     (a try without the tools)

It downloads nothing. What the tools folder has to look like is in docs/packaging.md. It needs Python 3.9 and cargo.
"""

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import stat
import struct
import subprocess
import sys
import tarfile
import time
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PACKAGE = "wittymediarenamer"
NAME = "WittyMediaRenamer"
DATA = "WittyMediaRenamer-data"
SYSTEMS = {
    "aarch64-apple-darwin": ("macos", "arm64"),
    "x86_64-apple-darwin": ("macos", "x64"),
    "x86_64-pc-windows-msvc": ("windows", "x64"),
    "aarch64-pc-windows-msvc": ("windows", "arm64"),
    "x86_64-unknown-linux-gnu": ("linux", "x64"),
    "aarch64-unknown-linux-gnu": ("linux", "arm64"),
    "i686-unknown-linux-gnu": ("linux", "386"),
    "armv7-unknown-linux-gnueabihf": ("linux", "armv7"),
    "x86_64-unknown-freebsd": ("freebsd", "x64"),
}
TOOLS = ("ffmpeg", "handbrake", "vlc")
# VLC's own windows. The preview draws its picture itself.
VLC_LEFT_OUT = re.compile(r"^lib(macosx|qt|skins2|ncurses|minimal_macosx)_plugin\.")


class Problem(Exception):
    pass


def run(cmd, **more):
    done = subprocess.run([str(c) for c in cmd], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, **more)
    return done.returncode, done.stdout.decode("utf-8", "replace")


def host():
    code, out = run(["rustc", "-vV"], cwd=ROOT)
    if code:
        raise Problem("rustc doesn't run:\n" + out)
    return re.search(r"^host: (\S+)", out, re.M)[1]


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for part in iter(lambda: f.read(1 << 20), b""):
            h.update(part)
    return h.hexdigest()


# ---------------------------------------------------------------- What a file is


def machines(path):
    """The systems and processors a program or library is for, from its first bytes."""
    with open(path, "rb") as f:
        b = f.read(4096)
    cpu = {0x0100000C: "arm64", 0x01000007: "x64"}
    if b[:4] == b"\xcf\xfa\xed\xfe":
        return {("macos", cpu.get(struct.unpack_from("<I", b, 4)[0], "?"))}
    if b[:4] == b"\xca\xfe\xba\xbe":
        n = min(struct.unpack_from(">I", b, 4)[0], 20)
        return {("macos", cpu.get(struct.unpack_from(">I", b, 8 + 20 * i)[0], "?")) for i in range(n)}
    if b[:4] == b"\x7fELF":
        return {("freebsd" if b[7] == 9 else "linux", {3: "386", 40: "armv7", 62: "x64", 183: "arm64"}.get(struct.unpack_from("<H", b, 18)[0], "?"))}
    if b[:2] == b"MZ":
        at = struct.unpack_from("<I", b, 0x3C)[0]
        if at + 6 <= len(b) and b[at : at + 4] == b"PE\0\0":
            return {("windows", {0x8664: "x64", 0xAA64: "arm64"}.get(struct.unpack_from("<H", b, at + 4)[0], "?"))}
    return set()


def check_machine(path, system):
    m = machines(path)
    if not m:
        raise Problem(f"{path} isn't a program or library")
    if system not in m:
        raise Problem(f"{path} is for {', '.join(' '.join(x) for x in sorted(m))}, not for {' '.join(system)}")


def check_alone(path, system):
    """That a program needs nothing the other computer may not have. Gives what couldn't be checked."""
    if system[0] == "macos" and shutil.which("otool"):
        _, out = run(["otool", "-L", path])
        needs = {l.split(" (")[0].strip() for l in out.splitlines() if l.startswith("\t")}
        other = sorted(n for n in needs if not n.startswith(("/usr/lib/", "/System/")))
        if other:
            raise Problem(f"{path} needs libraries that other computers don't have:\n  " + "\n  ".join(other))
        return None
    if system[0] == "linux" and shutil.which("readelf"):
        _, out = run(["readelf", "-d", path])
        needs = re.findall(r"\(NEEDED\).*?\[(.+?)\]", out)
        usual = re.compile(r"^(lib(c|m|dl|rt|pthread|util|resolv|mvec|gcc_s|stdc\+\+)\.so|ld-linux)")
        other = [n for n in needs if not usual.match(n)]
        return f"{path.name} needs these from the system: {', '.join(other)}" if other else None
    return f"{path.name}: what it needs from the system wasn't checked on this computer"


def ffmpeg_configuration(path):
    """How FFmpeg was built. FFmpeg keeps it in the program, so this works for another system's too."""
    data = path.read_bytes()
    found = [m.group().decode() for m in re.finditer(rb"--[\x20-\x7e]{8,}", data) if b"--enable-" in m.group() or b"--disable-" in m.group()]
    if not found:
        raise Problem(f"{path}: how it was built can't be read, so nobody can say whether it may be passed on")
    if any("--enable-nonfree" in f for f in found) or b"nonfree and unredistributable" in data:
        raise Problem(f"{path} was built with --enable-nonfree. Such a build may not be passed on")
    if b"FDK Tools" in data:
        raise Problem(f"{path} holds Fraunhofer's AAC encoder, which may not be passed on together with GPL parts")
    return max(found, key=len)


def ffmpeg_license(conf):
    three, gpl = "--enable-version3" in conf, "--enable-gpl" in conf
    if gpl:
        return "GPL-3.0-or-later" if three else "GPL-2.0-or-later"
    return "LGPL-3.0-or-later" if three else "LGPL-2.1-or-later"


# ---------------------------------------------------------------- The tools


def put(src, dst):
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dst)
    if os.name != "nt":
        dst.chmod(0o755)


def inside(path, top):
    try:
        path.resolve().relative_to(top.resolve())
        return True
    except ValueError:
        return False


def copy_tree(src, dst, skip=lambda n: False):
    for folder, dirs, names in os.walk(src):
        here = dst / Path(folder).relative_to(src)
        here.mkdir(parents=True, exist_ok=True)
        for n in sorted(names + [d for d in dirs if (Path(folder) / d).is_symlink()]):
            f = Path(folder) / n
            if skip(n) or n == ".DS_Store":
                continue
            if f.is_symlink():
                if not inside(f, src):
                    raise Problem(f"{f} points outside its folder")
                os.symlink(os.readlink(f), here / n)
            else:
                shutil.copy2(f, here / n)


def take_vlc(src, tools, system):
    """VLC's libraries, laid out as crates/wmr-preview/src/vlc.rs looks for them. Gives the main library."""
    if system[0] == "windows":
        lib_dir, names, to = src / "vlc", ["libvlc.dll", "libvlccore.dll"], tools / "vlc"
        plugins = lib_dir / "plugins"
    else:
        app = src / "VLC.app" / "Contents" / "MacOS"
        base = app if system[0] == "macos" and app.is_dir() else src / "vlc"
        lib_dir, plugins, to = base / "lib", base / "plugins", tools / "vlc" / "lib"
        names = ["libvlc.dylib", "libvlccore.dylib"] if system[0] == "macos" else ["libvlc.so.5", "libvlccore.so.9"]
    for n in names:
        if not (lib_dir / n).is_file():
            raise Problem(f"VLC's {n} isn't in {lib_dir}")
        check_machine(lib_dir / n, system)
    if not plugins.is_dir():
        raise Problem(f"VLC's plugins aren't in {plugins}")
    if system[0] == "windows":
        for n in names:
            put(lib_dir / n, to / n)
    else:
        copy_tree(lib_dir, to)
    copy_tree(plugins, tools / "vlc" / "plugins", VLC_LEFT_OUT.match)
    return to / names[0]


def vlc_version(lib):
    m = re.search(rb"(?<![\d.])(3\.0\.\d+(?:\.\d+)?) [A-Z][a-z]+", lib.parent.joinpath(lib.name.replace("libvlc", "libvlccore")).read_bytes()) or re.search(
        rb"(?<![\d.])(3\.0\.\d+(?:\.\d+)?) [A-Z][a-z]+", lib.read_bytes()
    )
    return m[1].decode() if m else ""


def take_tools(src, out, system, without, runs, notes):
    """Checks the tools and copies them. Gives a line for each in tools/SOURCES.txt."""
    pins = json.loads((ROOT / "scripts" / "tools.json").read_text("utf-8"))
    pins = pins["systems"].get("-".join(system), {})
    tools, ext, about = out / "tools", ".exe" if system[0] == "windows" else "", []

    def pinned(key, version):
        pin = pins.get(key) or {}
        want = pin.get("version", "")
        if not want:
            raise Problem(f"scripts/tools.json has no {key} for {'-'.join(system)}: where its source is has to be known before it is passed on")
        if not version:
            notes.append(f"{key}: its version couldn't be read here. scripts/tools.json says {want}")
        elif want not in version:
            raise Problem(f"{key} is {version}, but scripts/tools.json gives the source of {want}. The two have to match")
        return pin

    def write(title, version, pin, files, license_, more=()):
        about.append(
            "\n".join(
                [title, f"  Version:  {version or pin['version']}", f"  License:  {license_}", f"  Built by: {pin['build']}", f"  Source:   {pin['source']}"]
                + ([f"  And:      {pin['recipe']}"] if pin.get("recipe") else [])
                + list(more)
                + [f"  SHA-256:  {sha256(f)}  {f.relative_to(tools).as_posix()}" for f in files]
            )
        )

    if "ffmpeg" not in without:
        files, confs, version = [], [], ""
        for n in ("ffmpeg", "ffprobe"):
            f = src / (n + ext)
            if not f.is_file():
                raise Problem(f"{f} is missing")
            check_machine(f, system)
            confs.append(ffmpeg_configuration(f))
            notes.append(check_alone(f, system))
            put(f, tools / f.name)
            files.append(tools / f.name)
            if runs:
                code, text = run([files[-1], "-version"])
                if code or "configuration:" not in text:
                    raise Problem(f"{f} doesn't run:\n{text[:500]}")
                if "--enable-nonfree" in text:
                    raise Problem(f"{f} was built with --enable-nonfree. Such a build may not be passed on")
                version = version or text.split(" version ", 1)[-1].split(" ", 1)[0]
        write("FFmpeg and ffprobe", version, pinned("ffmpeg", version), files, ffmpeg_license(confs[0]), [f"  Built as: {confs[0]}"])
    if "handbrake" not in without:
        f = src / ("HandBrakeCLI" + ext)
        if not f.is_file():
            raise Problem(f"{f} is missing")
        check_machine(f, system)
        if b"FDK Tools" in f.read_bytes():
            raise Problem(f"{f} holds Fraunhofer's AAC encoder, which may not be passed on together with GPL parts")
        notes.append(check_alone(f, system))
        put(f, tools / f.name)
        version = ""
        if runs:
            code, text = run([tools / f.name, "--version"])
            m = re.search(r"HandBrake (\d+\.\d+\.\d+)", text)
            if code or not m:
                raise Problem(f"{f} doesn't run:\n{text[:500]}")
            version = m[1]
        write("HandBrakeCLI", version, pinned("handbrake", version), [tools / f.name], "GPL-2.0-only")
    if "vlc" not in without:
        lib = take_vlc(src, tools, system)
        version = vlc_version(lib)
        n = sum(1 for p in (tools / "vlc" / "plugins").rglob("*") if p.is_file())
        write(
            "VLC (libVLC and its plugins, for the preview)",
            version,
            pinned("vlc", version),
            [lib.resolve()],
            "libVLC: LGPL-2.1-or-later. Several plugins: GPL-2.0-or-later, and so the folder as a whole",
            [f"  Files:    {n} plugins, without those that draw VLC's own windows"],
        )
    if about:
        text = (
            "The programs in this folder were made by others. They are here unchanged. Thank you to everyone who wrote them.\n"
            "Their licenses are in the licenses folder, and THIRD-PARTY.md says more.\n"
            "You may replace any of them with a build of your own.\n\n" + "\n\n".join(about) + "\n"
        )
        (tools / "SOURCES.txt").write_text(text, "utf-8")


# ---------------------------------------------------------------- The program


def cargo_metadata():
    code, out = run(["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"], cwd=ROOT)
    if code:
        raise Problem("cargo said:\n" + out)
    return json.loads(out[out.index("{") :])


def build(target, own, jobs, offline):
    meta = cargo_metadata()
    env = dict(os.environ)
    # Folder names of the computer it is built on, a person's account name among them, stay out of the program.
    flags = [f for f in env.get("CARGO_ENCODED_RUSTFLAGS", "").split("\x1f") if f] or env.get("RUSTFLAGS", "").split()
    cargo_home = Path(env.get("CARGO_HOME") or Path.home() / ".cargo")
    flags += [f"--remap-path-prefix={Path.home()}=home", f"--remap-path-prefix={cargo_home}=cargo", f"--remap-path-prefix={ROOT}=."]
    if "windows" in target:
        # Nothing of Microsoft's has to be installed first.
        flags += ["-Ctarget-feature=+crt-static"]
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    env.pop("RUSTFLAGS", None)
    cmd = ["cargo", "build", "--release", "--locked", "-p", PACKAGE]
    cmd += ([] if own else ["--target", target]) + (["-j", str(jobs)] if jobs else []) + (["--offline"] if offline else [])
    print("Building:", " ".join(cmd), flush=True)
    if subprocess.run(cmd, cwd=ROOT, env=env).returncode:
        raise Problem("The program didn't compile. See above")
    top = Path(meta["target_directory"]) / ("release" if own else f"{target}/release")
    return top / (PACKAGE + (".exe" if "windows" in target else ""))


# ---------------------------------------------------------------- The archive


def everything(top):
    out = []
    for folder, dirs, names in os.walk(top):
        for n in names + [d for d in dirs if (Path(folder) / d).is_symlink()]:
            out.append(Path(folder) / n)
    return sorted(out, key=lambda p: p.relative_to(top).as_posix())


def archive(folder, system):
    if system[0] in ("linux", "freebsd"):
        to = folder.with_name(folder.name + ".tar.gz")

        def plain(i):
            i.uid = i.gid = 0
            i.uname = i.gname = ""
            return i

        with tarfile.open(to, "w:gz") as t:
            for f in everything(folder):
                t.add(f, f"{folder.name}/{f.relative_to(folder).as_posix()}", filter=plain)
        return to
    to = folder.with_name(folder.name + ".zip")
    with zipfile.ZipFile(to, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for f in everything(folder):
            st = f.lstat()
            i = zipfile.ZipInfo(f"{folder.name}/{f.relative_to(folder).as_posix()}", time.localtime(max(st.st_mtime, 315619200))[:6])
            i.create_system, i.compress_type = 3, zipfile.ZIP_DEFLATED
            if f.is_symlink():
                i.external_attr = (stat.S_IFLNK | 0o777) << 16
                z.writestr(i, os.readlink(f))
            else:
                runs = st.st_mode & 0o111 or f.suffix in (".exe", ".dll")
                i.external_attr = (stat.S_IFREG | (0o755 if runs else 0o644)) << 16
                with open(f, "rb") as src, z.open(i, "w", force_zip64=st.st_size > 1 << 31) as dst:
                    shutil.copyfileobj(src, dst, 1 << 20)
    return to


def private_words():
    """What must not be in anything passed on: this computer's home folder."""
    home = str(Path.home())
    return [home.encode(), home.replace("\\", "/").encode()] if len(home) > 5 else []


# ---------------------------------------------------------------- All of it


def main():
    a = argparse.ArgumentParser(description="Makes the portable folder and its archive. Downloads nothing.")
    a.add_argument("--tools", type=Path, help="the folder with FFmpeg, HandBrakeCLI and VLC. See docs/packaging.md")
    a.add_argument("--without", action="append", choices=TOOLS, default=[], help="leave this one out")
    a.add_argument("--target", choices=sorted(SYSTEMS), help="the system to package for. Default: this one")
    a.add_argument("--program", type=Path, help="a program that is built already")
    a.add_argument("--out", type=Path, default=ROOT / "target" / "portable", help="where to put the result")
    a.add_argument("--build", help="the name of a release's build, such as 2026.12.30-testing.10, for the file names")
    a.add_argument("--jobs", type=int, help="how many processors to build with")
    a.add_argument("--offline", action="store_true", help="don't let cargo use the network")
    args = a.parse_args()

    here = host()
    target = args.target or here
    if target not in SYSTEMS:
        raise Problem(f"There is no portable folder for {target}")
    system, without = SYSTEMS[target], sorted(set(args.without))
    if set(without) != set(TOOLS):
        if not args.tools:
            raise Problem("Say where the tools are with --tools, or leave them out with --without")
        if not args.tools.is_dir():
            raise Problem(f"{args.tools} isn't a folder")
    runs = target == here

    program = args.program or build(target, target == here, args.jobs, args.offline)
    if not program.is_file():
        raise Problem(f"{program} isn't there")
    check_machine(program, system)

    version = args.build or next(p["version"] for p in cargo_metadata()["packages"] if p["name"] == PACKAGE)
    tail = "" if not without else "-without-tools" if set(without) == set(TOOLS) else "-without-" + "-".join(without)
    if args.build:
        # As the server's downloads are named. The release says in its notes what is left out.
        final = args.out.resolve() / f"{NAME}-{version}-{system[0]}-{system[1].replace('x64', 'amd64')}"
    else:
        final = args.out.resolve() / f"{NAME}-{version}-{'-'.join(system)}{tail}"
    if (final / DATA).exists():
        raise Problem(f"{final} was used: it has settings in {DATA}. Move or delete it first")
    # Made in a place of its own, so that a run that stops leaves nothing half done under the real name.
    work = args.out.resolve() / ".making"
    shutil.rmtree(work, ignore_errors=True)
    folder = work / final.name
    folder.mkdir(parents=True)
    try:
        fill(args, folder, program, system, version, without, runs)
        to = archive(folder, system)
        if final.exists():
            shutil.rmtree(final)
        folder.replace(final)
        to = to.replace(final.with_name(to.name))
    finally:
        shutil.rmtree(work, ignore_errors=True)
    to.with_name(to.name + ".sha256").write_text(f"{sha256(to)}  {to.name}\n", "utf-8")
    files = everything(final)
    size = sum(f.lstat().st_size for f in files)
    print(f"{final}\n  {len(files)} files, {size / 1e6:.1f} MB\n{to}\n  {to.stat().st_size / 1e6:.1f} MB")


def for_terminals(exe):
    """The same program as one that belongs to a terminal. Windows decides that by two bytes in the file: with one kind,
    a black window comes along when it is opened from a menu, and with the other nothing is shown in a terminal.
    `wittymediarenamer` in a terminal finds the .com first."""
    b = bytearray(exe.read_bytes())
    at = struct.unpack_from("<I", b, 0x3C)[0] + 4 + 20 + 68
    if struct.unpack_from("<H", b, at)[0] not in (2, 3):
        raise Problem(f"{exe} isn't laid out as expected")
    struct.pack_into("<H", b, at, 3)
    to = exe.with_suffix(".com")
    to.write_bytes(b)
    return to


def fill(args, folder, program, system, version, without, runs):
    """Puts everything into the folder and checks it."""
    notes = []
    exe = folder / (PACKAGE + (".exe" if system[0] == "windows" else ""))
    put(program, exe)
    if system[0] == "windows":
        exe = for_terminals(exe)
    notes.append(check_alone(exe, system))
    for n in ("README.md", "LICENSE", "THIRD-PARTY.md"):
        shutil.copyfile(ROOT / n, folder / n)
    copy_tree(ROOT / "docs", folder / "docs")
    copy_tree(ROOT / "licenses", folder / "licenses")
    cmd = [sys.executable, ROOT / "scripts" / "crates.py", "--output", folder / "licenses" / "RUST-CRATES.txt"]
    code, text = run(cmd + (["--offline"] if args.offline else []))
    if code:
        raise Problem(text)
    if set(without) != set(TOOLS):
        take_tools(args.tools.resolve(), folder, system, without, runs, notes)

    if runs:
        # In a data folder of its own, so none is left in what is passed on.
        scratch = args.out.resolve() / ".try-data"
        code, text = run([exe, "--data", scratch, "--version"])
        shutil.rmtree(scratch, ignore_errors=True)
        if code or PACKAGE not in text:
            raise Problem(f"The packaged program doesn't run:\n{text[:500]}")
    if (folder / DATA).exists():
        raise Problem(f"{DATA} got into the package")
    for f in everything(folder):
        if not f.is_symlink() and any(w in f.read_bytes() for w in private_words()):
            raise Problem(f"{f} holds the name of this computer's home folder")

    for n in filter(None, notes):
        print("Note:", n)
    print("Packing", flush=True)


if __name__ == "__main__":
    try:
        main()
    except Problem as e:
        sys.exit(f"Stopped: {e}")
