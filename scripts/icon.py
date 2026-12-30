#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 WittyWilla and contributors
"""Draws the app's icon in every form it is needed in, into assets/icon.

    python3 scripts/icon.py            draws all of them again
    python3 scripts/icon.py --check    says whether the drawing is still the one in this file

The numbers below are the only place where the icon is described. It needs Python 3.9 and nothing else.
"""

import math
import struct
import sys
import zlib
from pathlib import Path

TO = Path(__file__).resolve().parent.parent / "assets" / "icon"

# Witty's ring, open at the top right with a dot in the gap, around two lines of which one is being renamed.
# All lengths are shares of the picture's width, from its middle.
GROUND, RING, FIRST = (0x0F, 0x11, 0x14), (0x57, 0xDB, 0xA8), (0x7F, 0x85, 0x91)
HALF, ROUND = 0.46, 0.21
RADIUS, THICK = 0.29, 0.034
OPEN_FROM, OPEN_TO = -92.0, -18.0
DOT_AT, DOT = -55.0, 0.048
LEFT, LINE = -0.135, 0.031
LINES = [(-0.06, 0.27, FIRST), (0.07, 0.19, RING)]

PNGS = (16, 24, 32, 48, 64, 128, 256, 512, 1024)
ICO = (16, 24, 32, 48, 64, 128, 256)
ICNS = ((b"icp4", 16), (b"icp5", 32), (b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024), (b"ic11", 32), (b"ic12", 64), (b"ic13", 256), (b"ic14", 512))


def svg():
    n = 1024
    c = n / 2
    color = lambda x: "#%02x%02x%02x" % x
    f = lambda x: f"{x:.2f}".rstrip("0").rstrip(".")
    at = lambda deg: (f(c + math.cos(math.radians(deg)) * RADIUS * n), f(c + math.sin(math.radians(deg)) * RADIUS * n))
    (x0, y0), (x1, y1), (dx, dy) = at(OPEN_TO), at(OPEN_FROM), at(DOT_AT)
    r = f(RADIUS * n)
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {n} {n}" width="{n}" height="{n}">',
        "<title>WittyMediaRenamer</title>",
        f'<rect x="{f(c - HALF * n)}" y="{f(c - HALF * n)}" width="{f(2 * HALF * n)}" height="{f(2 * HALF * n)}" rx="{f(ROUND * n)}" fill="{color(GROUND)}"/>',
        f'<path d="M{x0} {y0}A{r} {r} 0 1 1 {x1} {y1}" fill="none" stroke="{color(RING)}" stroke-width="{f(2 * THICK * n)}"/>',
        f'<circle cx="{dx}" cy="{dy}" r="{f(DOT * n)}" fill="{color(RING)}"/>',
    ]
    for y, length, col in LINES:
        out.append(
            f'<path d="M{f(c + LEFT * n)} {f(c + y * n)}h{f(length * n)}" stroke="{color(col)}" stroke-width="{f(2 * LINE * n)}" stroke-linecap="round"/>'
        )
    return "\n".join(out + ["</svg>", ""])


def dots(n):
    """The same shapes as rows of red, green, blue and how solid. Each edge is as soft as one dot is wide."""
    soft = lambda d: min(max(0.5 - d, 0.0), 1.0)
    a = math.radians(DOT_AT)
    dot = (math.cos(a) * RADIUS * n, math.sin(a) * RADIUS * n)
    rows = []
    for y in range(n):
        row = []
        rows.append(row)
        py = y + 0.5 - n / 2
        for x in range(n):
            px = x + 0.5 - n / 2
            qx, qy = max(abs(px) - (HALF - ROUND) * n, 0.0), max(abs(py) - (HALF - ROUND) * n, 0.0)
            alpha = soft(math.hypot(qx, qy) - ROUND * n)
            if alpha == 0:
                row.append((0, 0, 0, 0))
                continue
            parts = []
            deg = math.degrees(math.atan2(py, px))
            if not OPEN_FROM <= deg <= OPEN_TO:
                parts.append((soft(abs(math.hypot(px, py) - RADIUS * n) - THICK * n), RING))
            parts.append((soft(math.hypot(px - dot[0], py - dot[1]) - DOT * n), RING))
            for cy, length, col in LINES:
                dx = px - min(max(px, LEFT * n), (LEFT + length) * n)
                parts.append((soft(math.hypot(dx, py - cy * n) - LINE * n), col))
            now = GROUND
            for k, col in parts:
                if k:
                    now = tuple(o * (1 - k) + c * k for o, c in zip(now, col))
            row.append((*(round(v) for v in now), round(alpha * 255)))
    return rows


def png(n):
    rows = b"".join(b"\0" + b"".join(bytes(d) for d in row) for row in dots(n))
    part = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    head = struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", head) + part(b"IDAT", zlib.compress(rows, 9)) + part(b"IEND", b"")


def bmp(w, h, ground, panel, size, at):
    """A picture for the Windows installer: a plain ground, a dark panel at the left, and the icon on it."""
    raw = dots(size)
    out = bytearray()
    for y in range(h - 1, -1, -1):
        row = bytearray()
        for x in range(w):
            under = GROUND if x < panel else ground
            ix, iy = x - at[0], y - at[1]
            if 0 <= ix < size and 0 <= iy < size:
                r, g, b, a = raw[iy][ix]
                under = tuple(round(u * (255 - a) / 255 + v * a / 255) for u, v in zip(under, (r, g, b)))
            row += bytes(reversed(under))
        out += row + bytes(-len(row) % 4)
    return b"BM" + struct.pack("<IHHI", 54 + len(out), 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, w, h, 1, 24, 0, len(out), 3780, 3780, 0, 0) + out


def main():
    if sys.argv[1:] == ["--check"]:
        have = (TO / "icon.svg").read_text("utf-8") if (TO / "icon.svg").is_file() else ""
        missing = [n for n in ("icon.ico", "icon.icns", "icon.png", "banner.bmp", "welcome.bmp", *(f"icon-{s}.png" for s in PNGS)) if not (TO / n).is_file()]
        if have != svg() or missing:
            sys.exit("assets/icon isn't up to date. Run scripts/icon.py")
        return print("The icon is up to date")
    TO.mkdir(parents=True, exist_ok=True)
    (TO / "icon.svg").write_bytes(svg().encode())
    all_ = {n: png(n) for n in PNGS}
    for n, b in all_.items():
        (TO / f"icon-{n}.png").write_bytes(b)
    (TO / "icon.png").write_bytes(all_[512])
    head, data, at = struct.pack("<HHH", 0, 1, len(ICO)), b"", 6 + 16 * len(ICO)
    for n in ICO:
        head += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(all_[n]), at + len(data))
        data += all_[n]
    (TO / "icon.ico").write_bytes(head + data)
    body = b"".join(k + struct.pack(">I", len(all_[n]) + 8) + all_[n] for k, n in ICNS)
    (TO / "icon.icns").write_bytes(b"icns" + struct.pack(">I", len(body) + 8) + body)
    white = (255, 255, 255)
    (TO / "banner.bmp").write_bytes(bmp(493, 58, white, 0, 44, (440, 7)))
    (TO / "welcome.bmp").write_bytes(bmp(493, 312, white, 164, 112, (26, 36)))
    print(f"Drawn into {TO}")


if __name__ == "__main__":
    main()
