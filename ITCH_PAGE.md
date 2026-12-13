# itch.io release kit

Everything you need to publish, in the order you'll need it.

## 1. Build the files to upload

```sh
scripts/package.sh                # native zip for the machine you are on
scripts/build_web.sh              # browser zip (index.html at the zip root)
```

Windows and macOS builds are easiest to get from the GitHub Actions workflow
(`.github/workflows/release.yml`), which builds all platforms on tag push. Or run
`scripts/package.sh` on each OS.

| Upload | itch.io setting |
|---|---|
| `quantum-solitaire-web.zip` | Kind of project: **HTML**. Tick **This file will be played in the browser**. Viewport: **1280 × 800**. Enable **Fullscreen button**. Tick **Mobile friendly** only if you've tested touch. |
| `quantum-solitaire-2.0.0-windows-x64.zip` | Platform: Windows |
| `quantum-solitaire-2.0.0-linux-x64.zip` | Platform: Linux |
| `quantum-solitaire-2.0.0-macos-arm64.zip` / `-x64.zip` | Platform: macOS |

## 2. Page settings

- **Title:** Quantum Solitaire
- **Project URL:** pick something short, e.g. `quantum-solitaire`
- **Short description / tagline** (max ~100 chars):
  `Five solitaire games on a table that obeys physics. Fling cards, bat them with flippers, flip gravity.`
- **Kind of project:** HTML (if you upload the browser build) or Downloadable
- **Classification:** Games
- **Release status:** Released
- **Pricing:** Free / "$0 or donate" (a good default for a first release)
- **Genre:** Card Game
- **Tags** (itch allows 10): `solitaire`, `card-game`, `physics`, `singleplayer`, `casual`, `relaxing`, `arcade`, `pinball`, `puzzle`, `2d`
- **Made with:** Rust (type it in), Macroquad
- **Average session:** A few minutes
- **Languages:** English
- **Inputs:** Mouse, Keyboard (and Touchscreen only if you've tested it)
- **Accessibility:** Colour-blind friendly (four-colour deck option), configurable volume, playable with the mouse only
- **Multiplayer:** none
- **Links / Community:** turn on Comments so players can report bugs

## 3. Description (paste into the page editor)

```markdown
# Solitaire, but the cards are alive.

**Quantum Solitaire** is five classic solitaire games on a table with real physics.
Cards are rigid bodies — they spin when hit, slide, bounce, and settle flat. Win the
game the quiet way, or fling cards into bumpers, bat them around with pinball
flippers, drop gravity to the Moon, or reverse it and let them fall upward.

## Five games
- **Klondike** — Draw 1 or Draw 3
- **FreeCell** — with proper multi-card moves
- **Spider** — 1, 2 or 4 suits
- **Yukon**
- **Golf** — clear seven columns, one rank at a time

## Features
- **Click a card** to play it, or drag it yourself
- **Daily Deal** — the same shuffle for everyone, every day
- **Retry any deal**, undo and redo, and hints that show you *where* to move
- **Resume** an unfinished game right where you left it
- **17 achievements**, win streaks, and a combo / Overdrive scoring system
- **Physics playground**: flippers, bumpers, table slam, vortex, four gravity modes
- Colour-blind friendly four-colour deck, six table themes
- Plays with just a mouse. Saves automatically.

## Controls
Click or drag cards. Right-click or hold **F** for flippers. **Z**/**X** undo/redo,
**H** hint, **N** new deal, **Y** retry the same deal, **G**/**M** gravity.
Full list in the game's *How to play* screen. **F11** toggles fullscreen.

## Feedback
Found a bug or have an idea? Leave a comment below — please say which game mode you
were playing and what your window size was.
```

## 4. Cover image and screenshots

itch.io wants a **cover image of 630 × 500 px** (it crops/scales other sizes) plus screenshots.

```sh
scripts/screenshots.sh            # -> dist/screenshots/*.png
```

This plays a fixed, scripted tour of the real game and saves PNGs of just the game's
own window: the menu, all five modes, a hint, a table slam, Moon gravity with flippers
up, stats, settings, rules, pause, and the layout at 1920×1080, ultrawide and a small
window. It uses a throwaway config folder, so it never touches your saves. Needs a display.

Good picks for the page: `02-klondike`, `05-spider`, `08-slam`, `09-moon-gravity`,
`07-golf`, `10-stats`. For the **cover**, crop `08-slam.png` or `09-moon-gravity.png` to
630 × 500 — the card pile in mid-air is the most eye-catching. A short looping GIF of a
slam or a flipper kick as the first image performs well; record that yourself.

## 5. Pushing with butler (optional, recommended for updates)

[butler](https://itch.io/docs/butler/) uploads builds and only sends the changed bytes.

```sh
butler login
butler push dist/quantum-solitaire-2.0.0-windows-x64.zip  YOURNAME/quantum-solitaire:windows  --userversion 2.0.0
butler push dist/quantum-solitaire-2.0.0-linux-x64.zip    YOURNAME/quantum-solitaire:linux    --userversion 2.0.0
butler push dist/quantum-solitaire-2.0.0-macos-arm64.zip  YOURNAME/quantum-solitaire:mac      --userversion 2.0.0
butler push dist/quantum-solitaire-web.zip                YOURNAME/quantum-solitaire:web      --userversion 2.0.0
```

Channel names containing `windows`, `linux`, `mac` / `osx` and `web` are
auto-tagged with the right platform by itch.io.

## 5b. Troubleshooting the browser build

**"Failed to find index.html"** means itch.io unpacked the upload and `index.html` was not at the top level.

- **GitHub wraps every Actions artifact in an extra zip.** If you download `web` from a workflow run, you get
  `web.zip` *containing* `quantum-solitaire-web.zip`. Upload the **inner** zip, not the outer one.
  (`scripts/check_web_zip.py FILE.zip` tells you which you have.)
- **A stale upload is still ticked "played in the browser".** If the page has two uploads, itch runs the first
  one it finds. In *Edit game → Uploads*, delete the old file, or untick it.
- **Butler channels aren't browser-playable until you say so.** After the first `web` push, open
  *Edit game → Uploads*, find the `web` file and tick **This file will be played in the browser**.
  Set *Kind of project* to **HTML**. You only do this once; later pushes keep the setting.
- **Give it a minute.** After `butler push`, itch processes the build; the page can error until that finishes.
- **Test the zip locally:** `python3 scripts/check_web_zip.py dist/quantum-solitaire-web.zip`
  and `butler push --dry-run dist/quantum-solitaire-web.zip USER/GAME:web` (lists exactly what would be uploaded).

## 6. Before you publish — checklist

- [ ] Play each of the five modes to a win on a **release** build (`cargo run --release`)
- [ ] Play the browser build in a **fresh browser profile** and in a private window (saves fall back to memory there; the game must still work)
- [ ] Open the browser build **inside the itch.io page** (use a *Draft* page + "view page") — itch embeds games in an iframe, so test there, not just locally
- [ ] Windows: run the `.exe` on a Windows machine with no Rust installed. Confirm no console window appears
- [ ] macOS: the first launch may be blocked by Gatekeeper (the build is unsigned). Note in the description: *right-click → Open*. Signing needs an Apple Developer account
- [ ] Windows SmartScreen may warn about an unsigned `.exe` for new publishers — normal, goes away with reputation, or sign it
- [x] Licence: MIT (`LICENSE`). If you publish the source, add the repository link to the itch page
- [ ] Add 4–6 screenshots and a cover image
- [ ] Set the page to **Public** only when everything above is ticked
