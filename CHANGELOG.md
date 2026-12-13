# Changelog

## 2.0.0

First public release.

### Game
- Five modes: Klondike (Draw 1/3), FreeCell, Spider (1/2/4 suits), Yukon, **Golf**
- Click-to-move, redo, hints that show the destination, optional safe auto-play to foundations
- Seeded deals: numbered deals, **Daily Deal**, retry the same deal
- Resume an unfinished game
- 17 achievements, per-mode stats and best scores
- On-screen Undo / Redo / Hint / Auto-Finish buttons, so the game plays with a mouse or touch alone
- Welcome screen with the controls on first launch

### Physics
- Cards are rotated rigid bodies with mass, inertia and friction: hits cause spin, cards settle flat
- Real flippers (hold `F`), bumpers that hit the card's true shape, dragged stacks shove loose cards
- Four gravity modes (Earth, Moon, Zero-G, Reverse), slow-motion on big moments

### Polish and release
- Responsive layout: cards grow and centre on large and fullscreen windows
- Four-colour deck, six themes, volume control, fullscreen (`F11`)
- Window icon, versioned title, no console window on Windows
- Browser (WebAssembly) build with saves in local storage
- Saves are written atomically and never read from corrupt files

### Fixes since the original prototype
- Undo can no longer be used to farm points
- Foundation cards can no longer be pulled back out
- FreeCell run limits account for the destination column
- Cards thrown or kicked return home by themselves
- Win streak can no longer be dodged by abandoning a game
