# Wizard101 Duel TUI (`wdt`)

An unofficial, non-commercial, native Rust terminal recreation of classic **Wizard101** Arc 1 (2009–2019 Pre-Audit, Lv 1–50 Dragonspyre cap) Duel Circle card combat, paired with a standalone zero-TUI AI/protocol engine (`wdt-engine`).

*基于原生 Rust 终端复刻经典 **Wizard101 / 沃尔学院** 第一幕（Arc 1，2009–2019 Pre-Audit，Lv 1–50 龙脊山封顶）决斗圈卡牌 RPG，附带独立零 UI AI 与协议引擎 `wdt-engine`。*

> **Unofficial Fan Project Disclaimer**: Wizard101 Duel TUI (WDT) is not affiliated with, endorsed by, or sponsored by KingsIsle Entertainment, Inc. See [`NOTICE`](NOTICE) for trademark and asset-provenance details.

---

## Core Highlights | 核心亮点

- **Pseudo-3D Rotating Duel Circle（高清像素伪 3D 旋转决斗圈）**
  - Pure CPU 30 fps ray-plane 3D stone duel circle (`2×2 Quadrant` HD mode by default; hot-toggle `Halfblock` via `[G]`).
  - Five panoramic 360° Arc 1 skyboxes (Wizard City, Krokotopia, Marleybone, MooShu, Dragonspyre) with depth-sorted pillars, braziers, and combatant silhouettes.
  - Free 360° camera orbit via mouse drag or `Q`/`E`, scroll-wheel zoom, `0`/`R` reset, plus step-by-step `RoundTrace` 3D projectile/impact/floating-number cinematics.
- **Faithful Classic Arc 1 Rules（100% 原版规则 · Zero Homebrew）**
  - Synchronized 1v1–4v4 planning and ordered resolution: 7-pip cap, white/power pips, fizzle & dispel handling, and clean death redirection.
  - Strict 8-step LIFO hanging effects with same-source deduplication keys, dynamic Prism school conversion, Drain bypassing Absorb shields while ignoring heal modifiers (`Sanctuary` / `Infection` / `Doom and Gloom` / outgoing heal gear).
  - Pre-Audit Arc 1 signatures preserved: double-hit shield-breaking `Orthrus`, Lv 48 `Rebirth` (with `Forest Lord TC`), `Power Nova`, and the 10,000 HP Malistaire finale. Verified by **30 deterministic core & differential tests** in `wdt-core`.
  - Intentionally excludes post-Arc 1 / modern systems (Sun/Star/Moon enchants, Shadow pips, Archmastery, Crit/Block, Pierce, Roshambo).
- **Complete Arc 1 Career & Modes（完整生涯与玩法）**
  - 7-school wizard creation (`Fire`, `Ice`, `Storm`, `Myth`, `Life`, `Death`, `Balance`), gear closet, spellbook, TC shop, and Training Point trainer.
  - Dual-layer high-resolution maps: `240×120` Spiral Star Chart + 5 original Arc 1 world zone topology maps toggled with `[M]`.
  - 5 worlds / 68 encounters with AI companion Team-Up support (cooperates without breaking the player's `Feint`).
  - Static catalogs: **304 spells** (174 trained, 85 Treasure Cards, 45 item cards), **42 gear presets**, **12 minion templates**, **7 companion presets**, and **4 synchronized locales** (`zh-CN`, `zh-TW`, `en`, `ja`).
  - **20 deterministic tactical puzzles** (all BFS-verified), **5 interactive tutorials**, and **7-category post-duel AI coach diagnostics**.
- **Two Standalone Binaries & `WDI v1` Protocol（双二进制与协议）**
  - `wdt`: self-contained terminal game (zero audio, zero network, zero Kitty/Sixel dependency; full keyboard, mouse, and gamepad support via `gilrs` / XInput+WinMM on Windows).
  - `wdt-engine`: zero-TUI AI engine speaking line-delimited `WDI v1` over stdio (tested by `tools/sample_wdi_bot.py`), with masked `BotView` privacy enforcement.
- **ADR-014 Asset Provenance & License（资产合规与授权）**
  - **301** embedded `.px v3` sprites registered in [`assets/MANIFEST.toml`](assets/MANIFEST.toml) — currently **100% `source: original-wdt` (`GPL-3.0-only`)**, zero `adapted-w101` sprites, zero raw binary image/audio/ROM files.
  - Runtime `--original-art-only` mode, local override packs via `--assets-dir` / `assets_override/` with `Ctrl+R` hot reload, and continuous DMCA-strip verification (`python tools/public_source_check.py --check-dmca-strip`).

---

## Architecture | 4-Crate 单向依赖

```text
wdt-model (lib)  <--  wdt-core (lib)  <--  wdt-ai (lib + bin:wdt-engine)  <--  wdt-tui (bin:wdt)
```

- `wdt-model`: pure Arc 1 data schemas, career/deck validation, and i18n lookup (no RNG, no I/O).
- `wdt-core`: deterministic 1v1–4v4 state machine, LIFO resolver, `RoundTrace`, and masked `BotView`.
- `wdt-ai`: PIMC-MCTS duel planner, teammate coordinator, BFS puzzle verifier, coach analyzer, and `wdt-engine` (`WDI v1`).
- `wdt-tui`: pseudo-3D renderer, dual maps, career/hub UI, input handling, and embedded `.px v3` sprite store.

---

## Build from Source | 源码编译

Requires **Rust** (Edition 2024 toolchain) and **Python 3** (for data/sprite validation gates). On Linux, install `pkg-config` and `libudev-dev` for `gilrs`.

```sh
# 1. Run Python data, sprite, and public-source compliance gates
python tools/validate_data.py
python tools/sync_manifest.py --check
python tools/sprite_qa.py --check
python tools/public_source_check.py --check-dmca-strip

# 2. Check formatting, lints, and tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked

# 3. Build release binaries (target/release/wdt and target/release/wdt-engine)
cargo build --release --workspace --locked

# 4. Smoke test CLI & WDI v1 engine
./target/release/wdt --version
./target/release/wdt --help
python tools/sample_wdi_bot.py ./target/release/wdt-engine
```

---

## CLI Options | 命令行参数

### `wdt`

| Option | Description |
| :--- | :--- |
| `--lang <LANG>` | Interface language (`zh-CN` \| `zh-TW` \| `en` \| `ja`) |
| `--theme <THEME>` | Spiral world theme |
| `--engine-enemy <CMD>` | Use an external `WDI v1` engine command for enemies |
| `--assets-dir <DIR>` | Load external `.px v3` sprite pack from `DIR` |
| `--save-dir <DIR>` | Store save files in `DIR` |
| `--original-art-only` | Load only `source: original-wdt` (`GPL-3.0-only`) sprites |
| `--preview` | Open sprite preview mode |
| `-V`, `--version` | Print version |
| `-h`, `--help` | Print help |

### `wdt-engine`

| Usage | Description |
| :--- | :--- |
| `wdt-engine` | Start line-delimited `WDI v1` stdio session |
| `wdt-engine --arena [--games N] [--team-size 1\|2\|4] [--seed N] [--json]` | Run deterministic masked-view planner stress run |
| `wdt-engine -V` \| `--version` | Print version |
| `wdt-engine -h` \| `--help` | Print help |

---

## Controls Quick Reference | 快捷键速查

| Key / Input | Action |
| :--- | :--- |
| `↑` / `↓` / `←` / `→` | Navigate menus, map nodes, hand cards, and legal duel targets |
| `PgUp` / `PgDn`, `Home` / `End` | Page and jump to first / last entry in lists |
| `Tab` / `Shift+Tab` | Cycle tabs / panels |
| `Enter` / `Space` | Confirm / select card / cast on aimed target |
| `Esc` / `Backspace` | Cancel aim / step back / open pause menu |
| `1`–`7` | Quick-select hand slot 1–7 |
| `P` / `D` / `T` (`Y`) | Pass / Discard / Draw Treasure Card (duel) |
| `Shift+T` | Cycle Spiral world theme |
| `V` / `I` / `L` / `F` | Piles view / Inspect / Toggle combat log / Animation speed |
| `M` | Toggle World Zone map vs. Encounter list |
| `[` / `]` | Step previous / next replay frame |
| `Q` / `E` / Mouse Drag | Orbit 3D duel circle camera 360° |
| Mouse Wheel | Zoom camera in / out |
| `0` / `R` | Reset 3D camera |
| `G` | Toggle `2×2 Quadrant` HD / `Halfblock` render mode |
| `Ctrl+R` | Hot-reload `.px v3` sprites from `assets_override/` or `--assets-dir` |
| `Ctrl+C` | Quit |

Gamepad buttons map D-Pad (navigation), South (confirm), East (back), North (draw), West (pass), Select (inspect), LB/RB (camera orbit), and LT/RT (tab switch).

---

## License | 开源协议

Original WDT source code, tools, CI workflows, and `source: original-wdt` assets are licensed under **`GPL-3.0-only`** (see [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE)).
