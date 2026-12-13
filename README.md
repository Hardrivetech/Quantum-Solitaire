[![Release](https://github.com/Hardrivetech/Quantum-Solitaire/actions/workflows/release.yml/badge.svg)](https://github.com/Hardrivetech/Quantum-Solitaire/actions/workflows/release.yml)
# Quantum Solitaire — OMNI-EDITION

Five solitaire games on a table that obeys physics. Cards are real rigid bodies:
they spin when hit, slide, bounce, and settle flat. Fling them into bumpers, bat
them with flippers, flip gravity to the Moon or the ceiling — then get back to
winning.

**Game modes:** Klondike (Draw 1 / Draw 3) · FreeCell · Spider (1, 2 or 4 suits) · Yukon · Golf

## Features

- **Five games** with proper rules, undo/redo, hints that show *where* to move, and optional safe auto-play to the foundations
- **Click a card** to play it where it fits, or drag it yourself
- **Daily Deal** (same shuffle for everyone each day), numbered deals, and **retry the same deal**
- **Resume** an unfinished game exactly where you left it
- **17 achievements**, per-mode stats, win streaks, and a combo/Overdrive scoring system
- **Physics playground:** flippers, bumpers, table slam, vortex, four gravity modes
- Four-colour deck for colour-blind players, six table themes, adjustable volume
- Fully playable with mouse or touch — no keyboard needed

## Controls

**Mouse**

| Action | What it does |
|---|---|
| Click a card | Plays it to the best legal spot (foundation first) |
| Drag a card or run | Move it yourself |
| Double-click | Send to a foundation |
| Right-click | Kick the flippers |
| Toolbar | Undo · Redo · Hint · Auto-Finish · Pause · Settings |

**Keyboard**

| Key | Action | Key | Action |
|---|---|---|---|
| `Esc` | Pause | `Z` / `X` | Undo / Redo |
| `H` | Hint | `A` | Auto-finish (when all cards are face-up) |
| `N` | New deal | `Y` | Retry the same deal |
| `D` | Draw-1 / Draw-3 (Klondike) | `C` | Next table theme |
| `F` (hold) | Raise flippers | `Space` | Table slam |
| `B` (hold) | Vortex | `G` | Gravity on/off |
| `M` | Gravity mode: Earth / Moon / Zero-G / Reverse | `R` | Recall flying cards |
| `F11` or `Alt+Enter` | Fullscreen | `T` | Toggle Blitz timer (new deal) |

In the main menu: `1`–`5` pick a mode, `Enter` plays, `D` starts today's Daily Deal, `C` continues a saved game.

**Golf:** click a column's top card that is exactly one rank above or below the card on the play pile (no wrap-around). Clear all seven columns.

## Saves

Progress and settings are saved automatically.

| Platform | Location |
|---|---|
| Windows | `%APPDATA%\QuantumSolitaire\` |
| Linux / macOS | `~/.config/quantum_solitaire/` (or `$XDG_CONFIG_HOME`) |
| Browser | the browser's local storage for the page |

Delete that folder to start fresh. In the browser, clearing site data does the same.

## Building from source

Requires a recent stable Rust toolchain (edition 2024, Rust 1.88+).

```sh
cargo run --release               # play
cargo test                        # run the test suite (no window needed)
cargo run --release --no-default-features   # without sound (no audio libraries needed)
```

On Linux, sound needs the ALSA development headers (`libasound2-dev` on Debian/Ubuntu).

Release packaging:

```sh
scripts/package.sh                # zip for the current platform  -> dist/
scripts/build_web.sh              # browser build + zip for itch.io -> dist/
```

The browser build needs `rustup target add wasm32-unknown-unknown` and Node.js.

## Credits

© 2026 DriveBy Studios. Released under the [MIT License](LICENSE).

Built with [macroquad](https://github.com/not-fl3/macroquad). Open-source
dependency licences are listed in `THIRD_PARTY_NOTICES.txt`.
