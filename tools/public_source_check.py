# SPDX-License-Identifier: GPL-3.0-only
"""Check public-source hygiene and DMCA-strip fallback coverage."""

import argparse
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SPDX = "SPDX-License-Identifier: GPL-3.0-only"
FORBIDDEN_EXTENSIONS = {".png", ".apng", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".tif", ".tiff", ".ico", ".wad", ".mp3", ".wav", ".ogg", ".flac", ".pdf", ".bin"}
PRIVATE = ("AGENTS.md", "specs/", "docs/prompts/", "docs/research/", "local_ref/", "local_art_scratch/", "target/")
FALLBACK_SCHOOLS = ("fire", "ice", "storm", "myth", "life", "death", "balance")


def files_on_disk():
    return sorted((p for p in ROOT.rglob("*") if p.is_file() and not any(part in {".git", "__pycache__", "target"} for part in p.parts)), key=lambda p: p.relative_to(ROOT).as_posix())


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-dmca-strip", action="store_true")
    args = parser.parse_args(argv)
    errors, files = [], files_on_disk()
    rels = [p.relative_to(ROOT).as_posix() for p in files]
    for path, rel in zip(files, rels):
        if rel.startswith(("local_ref/", "local_art_scratch/", "assets_override/", "target/")):
            continue
        if path.suffix.lower() in FORBIDDEN_EXTENSIONS:
            errors.append(rel + ": forbidden raw media or binary extension")
        if rel.endswith((".rs", ".py")) or rel.startswith(".github/workflows/") and rel.endswith((".yml", ".yaml")):
            try:
                text = path.read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError) as exc:
                errors.append("{}: cannot read source ({})".format(rel, exc))
                continue
            if not any(SPDX in line for line in text.splitlines()[:6]):
                errors.append(rel + ": missing GPL SPDX header")
            if path.suffix.lower() == ".rs" and re.search(r"\b(?:std::net|TcpStream|UdpSocket)\b", text):
                errors.append(rel + ": network socket API is forbidden")
        if path.name == "Cargo.toml":
            text = path.read_text(encoding="utf-8")
            if re.search(r"(?im)^\s*(?:rodio|cpal|symphonia|tokio|reqwest|hyper|ureq)\s*=", text):
                errors.append(rel + ": audio/network dependency is forbidden")
    try:
        tracked = subprocess.check_output(["git", "-C", str(ROOT), "ls-files", "-z"], stderr=subprocess.DEVNULL).decode("utf-8").split("\0")
    except (OSError, subprocess.CalledProcessError):
        tracked = None
    if tracked is not None:
        for rel in tracked:
            if rel and (rel in PRIVATE or any(rel.startswith(prefix) for prefix in PRIVATE[1:]) or re.fullmatch(r"docs/[^/]+\.md", rel)):
                errors.append(rel + ": private path must not be git-tracked")
    if "assets/sprites" not in rels and not (ROOT / "assets/sprites").is_dir():
        errors.append("assets/sprites/: sprite directory is missing")
    if "assets/sprites" in rels or (ROOT / "assets/sprites").is_dir():
        sprite_paths = sorted((ROOT / "assets/sprites").rglob("*.px"))
        originals, adapted = [], []
        for path in sprite_paths:
            rel = path.relative_to(ROOT).as_posix()
            try:
                text = path.read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError) as exc:
                errors.append("{}: {}".format(rel, exc))
                continue
            source = re.search(r"^source:\s*(\S+)\s*$", text, re.M)
            if source and source.group(1) == "original-wdt":
                originals.append(rel)
            elif source and source.group(1) == "adapted-w101":
                adapted.append(rel)
            else:
                errors.append(rel + ": missing or invalid source tag")
        if args.check_dmca_strip:
            required = ["assets/sprites/fallback/school_{}.px".format(name) for name in FALLBACK_SCHOOLS]
            required += ["assets/sprites/ui/{}.px".format(name) for name in ("title_crest", "card_back", "pip_gold", "trophy")]
            required += ["assets/sprites/maps/spiral_map_fallback.px"]
            for rel in required:
                if rel not in originals:
                    errors.append(rel + ": required original-wdt fallback is missing")
            build = ROOT / "crates/wdt-tui/build.rs"
            if not build.exists():
                print("DMCA strip build-script check pending W0-E1: crates/wdt-tui/build.rs is not present.")
            else:
                text = build.read_text(encoding="utf-8")
                for token in ("EMBEDDED_PX3", "read_dir", "include_str!"):
                    if token not in text:
                        errors.append("crates/wdt-tui/build.rs: missing dynamic embedding token " + token)
            print("DMCA strip inventory: {} adapted sprites removed, {} original sprites remain.".format(len(adapted), len(originals)))
    if errors:
        print("Public-source checks failed:\n" + "\n".join("  ERROR: " + e for e in errors))
        return 1
    suffix = " Git tracking audit pending W0-R1" if tracked is None else " Git tracking inspected"
    print("Public-source checks passed: {} files inspected.{}".format(len(files), suffix))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
