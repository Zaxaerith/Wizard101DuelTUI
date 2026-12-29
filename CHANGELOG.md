# Changelog

All notable changes to **Wizard101 Duel TUI (`wdt`)** are documented in this file.

## [1.0.0] — 2026-12-29

First public release of **Wizard101 Duel TUI**, a faithful classic Arc 1 (2009–2019 Pre-Audit, Lv 1–50 Dragonspyre cap) terminal card RPG and standalone `WDI v1` AI engine.

### Core Engine & Data (`wdt-model`, `wdt-core`)
- Pure, deterministic 4-crate DAG: `wdt-model` → `wdt-core` → `wdt-ai` → `wdt-tui`.
- Classic Arc 1 rules with zero homebrew: 1v1–4v4 synchronized planning and ordered resolution, 7-pip cap, white/power pips, fizzle/dispel handling, death redirection, strict 8-step LIFO hanging effects with same-source deduplication keys, dynamic Prism conversion, and Drain bypassing Absorb shields while ignoring heal modifiers.
- Signature Pre-Audit spells retained: double-hit `Orthrus`, Lv 48 `Rebirth`, `Power Nova`, and the 10,000 HP Malistaire finale.
- `ResolutionStep` / `RoundTrace` per-caster snapshots (`submit_round_plans_traced`) driving cinematic playback without state drift.
- Static catalogs: 304 spells (174 trained, 85 Treasure Cards, 45 item cards), 42 gear presets, 12 minion templates, 7 companion presets, 5 worlds / 68 encounters, and 4 synchronized locales (`zh-CN`, `zh-TW`, `en`, `ja`).
- Privacy-preserving `BotView` exposing public `hand_count` without leaking hidden card IDs, seed, or deck order.
- 15 `wdt-model` unit tests and 30 `wdt-core` deterministic/differential tests.

### AI & Protocol (`wdt-ai`, `wdt-engine`)
- PIMC-MCTS duel planner consuming masked `BotView` beliefs with `hand_count` pressure modeling.
- `choose_companion_plans` cooperative ally AI that buffs/heals/traps for the human wizard without breaking reserved `Feint` traps.
- BFS-verified solver for all 20 tactical puzzles, 5 interactive tutorials, and 7-category post-duel AI coach diagnostics.
- Standalone `wdt-engine` binary supporting line-delimited `WDI v1` over stdio and `--arena` deterministic stress runs.

### Pseudo-3D TUI & Dual Maps (`wdt-tui`, `wdt`)
- Pure CPU 30 fps ray-plane pseudo-3D stone Duel Circle with default `2×2 Quadrant` HD mode (`[G]` hot-toggle to `Halfblock`) and terminal cell-aspect detection.
- 5 panoramic 360° Arc 1 skyboxes with depth-sorted pillars/braziers, 360° orbit (`Q`/`E`/mouse drag), scroll zoom, `0`/`R` reset, and step-by-step `RoundTrace` 3D projectile/impact/floating-number cinematics.
- Royal dual-gold title screen with 4-color gradient block logo, 7-school wizard creation, gear closet, spellbook, TC shop, Training Point trainer, Free Duel backdrop selector, and unified dossier UI.
- Classic Arc 1 duel HUD with bottom-left health globe, non-truncated enemy nameplates, and cropped/enlarged spell artwork across all 7 hand cards.
- Dual-layer high-resolution maps: `240×120` Spiral Star Chart + 5 Arc 1 world zone topology maps toggled with `[M]`.
- Crisp two-step keyboard targeting (cycles only legal targets, `Esc` cancels aim), full mouse support, `PgUp`/`PgDn`/`Home`/`End` navigation, and gamepad support (`gilrs` / Windows XInput + WinMM).
- Victory screen primary next-stage action (`NextStage`) with persistent bottom-left health globe.
- Hot-reloadable `.px v3` sprite store (`--assets-dir`, `assets_override/`, `Ctrl+R`) and `--original-art-only` mode.

### Assets, Compliance & CI
- **301** embedded `.px v3` sprites registered in `assets/MANIFEST.toml` (100% `source: original-wdt` under `GPL-3.0-only`, 0 `adapted-w101`, including 7 `240×120` maps).
- Continuous Python gates: `validate_data.py`, `sync_manifest.py --check`, `sprite_qa.py --check`, and `public_source_check.py --check-dmca-strip`.
- Cross-platform GitHub Actions CI (`linux-x86_64`, `macos-aarch64`, `windows-x86_64`) and tag-triggered release workflow packaging `wdt`, `wdt-engine`, `LICENSE`, `NOTICE`, `README.md`, and `CHANGELOG.md` with `SHA256SUMS.txt`.
