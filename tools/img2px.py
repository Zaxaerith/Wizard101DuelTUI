# SPDX-License-Identifier: GPL-3.0-only
"""Convert local PNG references into adapted-w101 dual-resolution .px sprites."""

import argparse
import math
import re
import struct
import zlib
from collections import Counter, deque
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SIZES = ((32, 40), (16, 20))
KEYS = "ABCDEFGHIJKLMNOPQRSTUVWX"


def decode_png(path):
    raw = path.read_bytes()
    if not raw.startswith(b"\x89PNG\r\n\x1a\n"):
        raise ValueError("only PNG inputs are supported by the dependency-free converter")
    offset, compressed, palette, alpha = 8, bytearray(), [], b""
    width = height = color_type = depth = None
    while offset < len(raw):
        size = struct.unpack(">I", raw[offset:offset + 4])[0]
        kind, data = raw[offset + 4:offset + 8], raw[offset + 8:offset + 8 + size]
        offset += size + 12
        if kind == b"IHDR":
            width, height, depth, color_type, compression, filtering, interlace = struct.unpack(">IIBBBBB", data)
            if depth != 8 or compression or filtering or interlace:
                raise ValueError("PNG must use 8-bit non-interlaced samples")
        elif kind == b"IDAT": compressed.extend(data)
        elif kind == b"PLTE": palette = [tuple(data[i:i + 3]) for i in range(0, len(data), 3)]
        elif kind == b"tRNS": alpha = data
        elif kind == b"IEND": break
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}.get(color_type)
    if not width or not height or channels is None: raise ValueError("unsupported PNG color type")
    stride, decoded, cursor, prior, rows = width * channels, zlib.decompress(compressed), 0, bytearray(width * channels), []
    for _ in range(height):
        filt = decoded[cursor]; cursor += 1
        row = bytearray(decoded[cursor:cursor + stride]); cursor += stride
        for i in range(stride):
            left, up = row[i - channels] if i >= channels else 0, prior[i]
            upper = prior[i - channels] if i >= channels else 0
            if filt == 1: predictor = left
            elif filt == 2: predictor = up
            elif filt == 3: predictor = (left + up) // 2
            elif filt == 4:
                p = left + up - upper
                predictor = min(((abs(p - left), left), (abs(p - up), up), (abs(p - upper), upper)))[1]
            elif filt == 0: predictor = 0
            else: raise ValueError("unsupported PNG filter")
            row[i] = (row[i] + predictor) & 255
        rows.append(row); prior = row
    pixels = []
    for row in rows:
        for x in range(width):
            sample = row[x * channels:(x + 1) * channels]
            if color_type == 6: rgba = tuple(sample)
            elif color_type == 2: rgba = (*sample, 255)
            elif color_type == 0: rgba = (sample[0],) * 3 + (255,)
            elif color_type == 4: rgba = (sample[0],) * 3 + (sample[1],)
            else:
                index = sample[0]
                if index >= len(palette): raise ValueError("PNG palette index out of range")
                rgba = palette[index] + ((alpha[index] if index < len(alpha) else 255),)
            pixels.append(rgba)
    return width, height, pixels


def remove_background(width, height, pixels):
    edges = [pixels[y * width + x][:3] for y in range(height) for x in range(width)
             if x in (0, width - 1) or y in (0, height - 1) if pixels[y * width + x][3] >= 128]
    if not edges: return pixels
    background = Counter(edges).most_common(1)[0][0]
    result, queue, seen = list(pixels), deque(), set()
    queue.extend((x, y) for x in range(width) for y in (0, height - 1))
    queue.extend((x, y) for y in range(height) for x in (0, width - 1))
    while queue:
        x, y = queue.popleft(); index = y * width + x
        if index in seen: continue
        seen.add(index); pixel = pixels[index]
        if pixel[3] < 128 or sum((pixel[i] - background[i]) ** 2 for i in range(3)) > 32 ** 2: continue
        result[index] = (0, 0, 0, 0)
        if x: queue.append((x - 1, y))
        if x + 1 < width: queue.append((x + 1, y))
        if y: queue.append((x, y - 1))
        if y + 1 < height: queue.append((x, y + 1))
    return result


def oklab(rgb):
    r, g, b = [v / 255 for v in rgb]
    def lin(v): return v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4
    r, g, b = map(lin, (r, g, b))
    l = .4122214708*r + .5363325363*g + .0514459929*b
    m = .2119034982*r + .6806995451*g + .1073969566*b
    s = .0883024619*r + .2817188376*g + .6299787005*b
    l, m, s = (v ** (1/3) for v in (l, m, s))
    return (.2104542553*l + .793617785*m - .0040720468*s, 1.9779984951*l - 2.428592205*m + .4505937099*s, .0259040371*l + .7827717662*m - .808675766*s)


def resize(width, height, pixels, out_w, out_h):
    visible = [(i % width, i // width) for i, p in enumerate(pixels) if p[3] >= 128]
    if not visible: raise ValueError("image has no visible pixels after background removal")
    left, right = min(x for x, _ in visible), max(x for x, _ in visible) + 1
    top, bottom = min(y for _, y in visible), max(y for _, y in visible) + 1
    scale = min((out_w - 2) / (right - left), (out_h - 2) / (bottom - top))
    rw, rh = max(1, round((right - left) * scale)), max(1, round((bottom - top) * scale))
    ox, oy, result = (out_w - rw) // 2, (out_h - rh) // 2, [(0, 0, 0, 0)] * (out_w * out_h)
    for y in range(rh):
        for x in range(rw):
            sx = left + min(right-left-1, x * (right-left) // rw)
            sy = top + min(bottom-top-1, y * (bottom-top) // rh)
            result[(oy+y)*out_w+ox+x] = pixels[sy*width+sx]
    return result


def quantize(grids):
    counts = Counter(p[:3] for grid in grids for p in grid if p[3] >= 128)
    colors = sorted(counts, key=lambda c: (-counts[c], c))
    if len(colors) > 24:
        points = {c: oklab(c) for c in colors}
        centers = [points[c] for c in colors[::max(1, math.ceil(len(colors)/24))][:24]]
        for _ in range(12):
            groups = [[] for _ in centers]
            for color in colors:
                point = points[color]
                ix = min(range(len(centers)), key=lambda i: sum((point[j]-centers[i][j])**2 for j in range(3)))
                groups[ix].append(color)
            centers = [tuple(sum(points[c][j]*counts[c] for c in group)/sum(counts[c] for c in group) for j in range(3)) if group else centers[i] for i, group in enumerate(groups)]
        rgb_of = {}
        for color in colors:
            point = points[color]
            i = min(range(len(centers)), key=lambda n: sum((point[j]-centers[n][j])**2 for j in range(3)))
            rgb_of[color] = tuple(round(sum(c[j]*counts[c] for c in groups[i])/sum(counts[c] for c in groups[i])) for j in range(3)) if groups[i] else color
        colors = sorted(set(rgb_of.values()))
    else: rgb_of = {color: color for color in colors}
    indexed = [[None if p[3] < 128 else colors.index(rgb_of[p[:3]]) for p in grid] for grid in grids]
    return colors, indexed


def convert(path, output, slug):
    w, h, pixels = decode_png(path)
    pixels = remove_background(w, h, pixels)
    grids = [resize(w, h, pixels, *size) for size in SIZES]
    colors, indexed = quantize(grids)
    lines = ["# Unofficial fan adaptation; not an official Wizard101 asset.", "# Source reference converted locally by WDT.", "format: px3", "slug: " + slug, "source: adapted-w101", "---palette---"]
    lines.extend("{}=#{:02X}{:02X}{:02X}".format(KEYS[i], *color) for i, color in enumerate(colors))
    for (gw, gh), grid in zip(SIZES, indexed):
        lines.append("---{}x{}---".format(gw, gh))
        lines.extend("".join("." if value is None else KEYS[value] for value in grid[y*gw:(y+1)*gw]) for y in range(gh))
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("w", encoding="utf-8", newline="\n") as stream:
        stream.write("\n".join(lines) + "\n")


def write_contact_sheet(outputs):
    tile_w, tile_h, gap, scale = 32, 40, 4, 2
    canvas_w = tile_w * 2 + gap * 3
    canvas_h = tile_h * 2 + gap * 3
    canvas = [(18, 20, 34)] * (canvas_w * canvas_h)
    for index, path in enumerate(outputs[:4]):
        lines = path.read_text(encoding="utf-8").splitlines()
        palette, rows, reading_palette, reading_grid = {}, [], False, False
        for line in lines:
            if line == "---palette---":
                reading_palette = True
            elif line == "---32x40---":
                reading_palette, reading_grid = False, True
            elif line.startswith("---"):
                reading_grid = False
            elif reading_palette and "=" in line:
                key, value = line.split("=", 1)
                palette[key] = tuple(int(value[pos:pos + 2], 16) for pos in (1, 3, 5))
            elif reading_grid and len(rows) < tile_h:
                rows.append(line)
        x0 = gap + (index % 2) * (tile_w + gap)
        y0 = gap + (index // 2) * (tile_h + gap)
        for y, row in enumerate(rows):
            for x, key in enumerate(row):
                if key in palette:
                    canvas[(y0 + y) * canvas_w + x0 + x] = palette[key]
    ppm = ["P3", "{} {}".format(canvas_w * scale, canvas_h * scale), "255"]
    for row in range(canvas_h):
        expanded = []
        for x in range(canvas_w):
            expanded.extend(["{} {} {}".format(*canvas[row * canvas_w + x])] * scale)
        ppm.extend(expanded * scale)
    target = ROOT / "local_art_scratch" / "contact_sheet.ppm"
    target.parent.mkdir(parents=True, exist_ok=True)
    with target.open("w", encoding="ascii", newline="\n") as stream:
        stream.write("\n".join(ppm) + "\n")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", nargs="?", type=Path)
    parser.add_argument("--slug")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--batch", type=Path)
    parser.add_argument("--out-dir", type=Path)
    parser.add_argument("--contact-sheet", action="store_true")
    args = parser.parse_args(argv)
    scratch = (ROOT / "local_art_scratch").resolve()
    def require_scratch(path):
        resolved = path.resolve()
        if resolved != scratch and scratch not in resolved.parents:
            parser.error("reference images must be inside local_art_scratch/")
        return resolved
    if args.batch:
        if not args.out_dir: parser.error("--batch requires --out-dir")
        batch_dir = require_scratch(args.batch)
        sources = sorted(p for p in batch_dir.iterdir() if p.suffix.lower() == ".png")
        for path in sources: convert(path, args.out_dir / (path.stem.lower() + ".px"), path.stem.lower())
        outputs = [args.out_dir / (p.stem.lower() + ".px") for p in sources]
    else:
        if not args.input or not args.slug: parser.error("single-image mode requires input and --slug")
        if not re.fullmatch(r"[a-z0-9_]+", args.slug): parser.error("--slug must be lowercase ASCII letters, digits, or underscores")
        source = require_scratch(args.input)
        output = args.out or ROOT / "assets/sprites/adapted" / (args.slug + ".px")
        convert(source, output, args.slug); outputs = [output]
    if args.contact_sheet:
        write_contact_sheet(outputs)
    print("Converted {} image(s) to adapted-w101 .px v3.".format(len(outputs)))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
