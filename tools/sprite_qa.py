# SPDX-License-Identifier: GPL-3.0-only
"""Validate .px v3 dimensions, palette, transparency, provenance, anti-slop quality, and manifest."""

import argparse
from collections import Counter, defaultdict
import hashlib
import json
import re
from pathlib import Path

try:
    import tomllib
except ImportError:
    tomllib = None

ROOT = Path(__file__).resolve().parent.parent
SPRITES = ROOT / "assets" / "sprites"
MANIFEST = ROOT / "assets" / "MANIFEST.toml"
SPDX = "SPDX-License-Identifier: GPL-3.0-only"
GRID_RE = re.compile(r"^---(\d+)x(\d+)---$")
COLOR_RE = re.compile(r"^#[0-9a-fA-F]{6}$")
SCHOOLS = {"fire", "ice", "storm", "myth", "life", "death", "balance"}

# Anti-Slop Quality Gate thresholds
MIN_CARD_COLORS = 8
MIN_MAP_COLORS = 14
MAX_DOMINANT_COLOR_RATIO = 0.62
MIN_OPAQUE_PIXELS_32X40 = 120
MAX_SILHOUETTE_GROUP = 4
SILHOUETTE_CHECK_CATEGORIES = ("spells", "characters")


def parse_sprite(path):
    rel = path.relative_to(ROOT).as_posix()
    errors, meta, palette, grids, comments = [], {}, {}, {}, []
    section, current = "header", None
    try:
        lines = path.read_text(encoding="utf-8").splitlines()
    except (OSError, UnicodeDecodeError) as exc:
        return {}, ["{}: {}".format(rel, exc)]
    for number, line in enumerate(lines, 1):
        stripped = line.strip()
        match = GRID_RE.fullmatch(stripped)
        if stripped == "---palette---":
            section, current = "palette", None
        elif match:
            current = (int(match.group(1)), int(match.group(2)))
            if current in grids:
                errors.append("{}:{} duplicate grid".format(rel, number))
            grids[current] = []
            section = "grid"
        elif section == "header":
            if stripped.startswith("#"):
                comments.append(stripped)
            elif stripped:
                if ":" not in line:
                    errors.append("{}:{} invalid header line".format(rel, number))
                else:
                    key, value = line.split(":", 1)
                    key = key.strip()
                    if key in meta:
                        errors.append("{}:{} duplicate header {}".format(rel, number, key))
                    meta[key] = value.strip()
        elif section == "palette":
            if not stripped or stripped.startswith("#"):
                continue
            if "=" not in stripped:
                errors.append("{}:{} invalid palette entry".format(rel, number))
                continue
            key, color = (part.strip() for part in stripped.split("=", 1))
            if len(key) != 1 or ord(key) > 127 or not key.isprintable() or key in {".", "#", " "}:
                errors.append("{}:{} palette key must be printable ASCII except '.', '#', or space".format(rel, number))
            if not COLOR_RE.fullmatch(color):
                errors.append("{}:{} invalid color {}".format(rel, number, color))
            if key in palette:
                errors.append("{}:{} duplicate palette key {}".format(rel, number, key))
            palette[key] = color.upper()
        elif section == "grid":
            grids[current].append(line)

    source = meta.get("source", "")
    if not lines or lines[0] != "# " + SPDX and source == "original-wdt":
        errors.append(rel + ": original-wdt must start with GPL SPDX header")
    if source == "adapted-w101":
        if SPDX in "\n".join(lines):
            errors.append(rel + ": adapted-w101 must not contain GPL SPDX")
        notice = " ".join(comments).lower()
        if "unofficial" not in notice or "fan adaptation" not in notice:
            errors.append(rel + ": adapted-w101 needs an unofficial fan adaptation notice")
    elif source != "original-wdt":
        errors.append(rel + ": source must be original-wdt or adapted-w101")
    if meta.get("format") != "px3":
        errors.append(rel + ": format must be px3")
    if meta.get("slug") != path.stem:
        errors.append(rel + ": slug must match filename stem")
    if not palette or len(palette) > 24:
        errors.append(rel + ": palette must contain 1..24 colors")
    if not grids:
        errors.append(rel + ": no grids found")

    category = path.parent.name
    is_map = category == "maps"
    required = {(240, 120), (160, 90), (96, 54)} if is_map else {(32, 40), (16, 20)}
    if not required.issubset(grids):
        errors.append(rel + ": missing required grids " + ", ".join("{}x{}".format(*d) for d in sorted(required - set(grids))))

    distinct_colors = 0
    max_color_ratio = 0.0
    silhouette_hash = None

    for dims, rows in grids.items():
        width, height = dims
        if len(rows) != height:
            errors.append("{}: {}x{} has {} rows, expected {}".format(rel, width, height, len(rows), height))
        for row_no, row in enumerate(rows, 1):
            if len(row) != width:
                errors.append("{}: {}x{} row {} width {}, expected {}".format(rel, width, height, row_no, len(row), width))
            unknown = set(row) - set(palette) - {"."}
            if unknown:
                errors.append("{}: undefined palette keys {}".format(rel, "".join(sorted(unknown))))
        if len(rows) == height and all(len(row) == width for row in rows):
            if is_map:
                perimeter = set(rows[0] + rows[-1] + "".join(row[0] + row[-1] for row in rows)) - {"."}
                if any(palette.get(key, "").lower() in {"#ffffff", "#fff"} for key in perimeter):
                    errors.append(rel + ": map perimeter contains a white edge")
                if dims in {(240, 120), (160, 90)}:
                    rgb_counts = Counter(palette[ch] for row in rows for ch in row if ch != "." and ch in palette)
                    opaque_total = sum(rgb_counts.values())
                    layer_colors = len(rgb_counts)
                    if opaque_total < width * height:
                        errors.append(
                            "{}: anti-slop map {}x{} contains {} transparent pixels (maps must be opaque)".format(
                                rel, width, height, width * height - opaque_total
                            )
                        )
                    if layer_colors < MIN_MAP_COLORS:
                        errors.append(
                            "{}: anti-slop map uses only {} distinct colors in {}x{} (minimum {})".format(
                                rel, layer_colors, width, height, MIN_MAP_COLORS
                            )
                        )
                    if opaque_total > 0:
                        top_rgb, top_count = rgb_counts.most_common(1)[0]
                        layer_ratio = float(top_count) / float(opaque_total)
                        if layer_ratio > MAX_DOMINANT_COLOR_RATIO:
                            errors.append(
                                "{}: anti-slop single color {} dominates {:.1f}% of {}x{} map pixels (max {:.0f}%)".format(
                                    rel, top_rgb, layer_ratio * 100.0, width, height, MAX_DOMINANT_COLOR_RATIO * 100.0
                                )
                            )
                        if dims == (240, 120):
                            distinct_colors = layer_colors
                            max_color_ratio = layer_ratio
                        elif distinct_colors == 0:
                            distinct_colors = layer_colors
                            max_color_ratio = layer_ratio
            else:
                if any(rows[y][x] != "." for x, y in ((0, 0), (width - 1, 0), (0, height - 1), (width - 1, height - 1))):
                    errors.append(rel + ": non-map grid has an opaque corner")
                if dims == (32, 40):
                    rgb_counts = Counter(palette[ch] for row in rows for ch in row if ch != "." and ch in palette)
                    opaque_total = sum(rgb_counts.values())
                    distinct_colors = len(rgb_counts)
                    if opaque_total < MIN_OPAQUE_PIXELS_32X40:
                        errors.append(
                            "{}: anti-slop 32x40 has only {} opaque pixels (minimum {})".format(
                                rel, opaque_total, MIN_OPAQUE_PIXELS_32X40
                            )
                        )
                    if distinct_colors < MIN_CARD_COLORS:
                        errors.append(
                            "{}: anti-slop 32x40 uses only {} distinct opaque colors (minimum {})".format(
                                rel, distinct_colors, MIN_CARD_COLORS
                            )
                        )
                    if opaque_total > 0:
                        top_rgb, top_count = rgb_counts.most_common(1)[0]
                        max_color_ratio = float(top_count) / float(opaque_total)
                        if max_color_ratio > MAX_DOMINANT_COLOR_RATIO:
                            errors.append(
                                "{}: anti-slop single color {} dominates {:.1f}% of 32x40 opaque pixels (max {:.0f}%)".format(
                                    rel, top_rgb, max_color_ratio * 100.0, MAX_DOMINANT_COLOR_RATIO * 100.0
                                )
                            )
                    mask = "".join("1" if ch != "." else "0" for row in rows for ch in row)
                    silhouette_hash = hashlib.sha256(mask.encode("ascii")).hexdigest()

    dims = ["{}x{}".format(*d) for d in sorted(grids, reverse=True)]
    return {
        "path": rel,
        "slug": meta.get("slug", ""),
        "source": source,
        "category": category,
        "dimensions": dims,
        "distinct_colors": distinct_colors,
        "max_color_ratio": max_color_ratio,
        "silhouette_hash": silhouette_hash,
    }, errors


def load_manifest():
    raw = MANIFEST.read_text(encoding="utf-8")
    if tomllib:
        return tomllib.loads(raw)
    manifest, current = {"sprites": []}, None
    for line in raw.splitlines():
        line = line.strip()
        if line == "[[sprites]]":
            current = {}
            manifest["sprites"].append(current)
        elif "=" in line and not line.startswith("#"):
            key, value = (part.strip() for part in line.split("=", 1))
            (current if current is not None else manifest)[key] = json.loads(value)
    return manifest


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    if not parser.parse_args(argv).check:
        parser.error("specify --check")
    entries, errors = [], []
    files = sorted(SPRITES.rglob("*.px"), key=lambda p: p.relative_to(ROOT).as_posix()) if SPRITES.is_dir() else []
    for path in files:
        entry, found = parse_sprite(path)
        entries.append(entry)
        errors.extend(found)

    # Anti-Slop cross-sprite silhouette uniqueness check
    max_groups = {}
    for cat in SILHOUETTE_CHECK_CATEGORIES:
        groups = defaultdict(list)
        for item in entries:
            if item.get("category") == cat and item.get("silhouette_hash"):
                groups[item["silhouette_hash"]].append(item["path"])
        max_groups[cat] = max((len(paths) for paths in groups.values()), default=0)
        for digest, paths in sorted(groups.items()):
            if len(paths) > MAX_SILHOUETTE_GROUP:
                sample = ", ".join(paths[:5])
                if len(paths) > 5:
                    sample += " (+{} more)".format(len(paths) - 5)
                errors.append(
                    "anti-slop silhouette clone group in {}: {} sprites share identical 32x40 opaque silhouette (max {}): {}".format(
                        cat, len(paths), MAX_SILHOUETTE_GROUP, sample
                    )
                )

    try:
        manifest = load_manifest()
        actual = {item["path"]: item for item in entries}
        registered = {item["path"]: item for item in manifest.get("sprites", [])}
        if manifest.get("schema_version") != 1 or set(actual) != set(registered):
            errors.append("assets/MANIFEST.toml does not match discovered sprites")
        for rel in sorted(set(actual) & set(registered)):
            for key in ("slug", "source", "category", "dimensions"):
                if actual[rel][key] != registered[rel].get(key):
                    errors.append("{} manifest field {} is out of sync".format(rel, key))
    except (OSError, UnicodeDecodeError, ValueError, KeyError) as exc:
        errors.append("assets/MANIFEST.toml: {}".format(exc))

    if errors:
        preview = errors[:40]
        extra = len(errors) - len(preview)
        body = "\n".join("  ERROR: " + e for e in preview)
        if extra > 0:
            body += "\n  ... ({} more errors omitted)".format(extra)
        print("Sprite QA failed ({} errors):\n{}".format(len(errors), body))
        return 1

    card_entries = [e for e in entries if e.get("category") != "maps"]
    map_entries = [e for e in entries if e.get("category") == "maps"]
    min_card_c = min((e["distinct_colors"] for e in card_entries), default=0)
    avg_card_c = (sum(e["distinct_colors"] for e in card_entries) / float(len(card_entries))) if card_entries else 0.0
    max_dom = max((e["max_color_ratio"] for e in card_entries), default=0.0) * 100.0
    min_map_c = min((e["distinct_colors"] for e in map_entries), default=0)
    print(
        "Sprite QA passed: {} .px sprites ({} cards/chars min {} / avg {:.1f} colors, max dominance {:.1f}%; "
        "{} maps min {} colors; max silhouette clones spells={}, characters={}).".format(
            len(files),
            len(card_entries),
            min_card_c,
            avg_card_c,
            max_dom,
            len(map_entries),
            min_map_c,
            max_groups.get("spells", 0),
            max_groups.get("characters", 0),
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
