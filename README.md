<img src="assets/logo/scopular-wordmark.svg" alt="Scopular by Opifex Studios" width="517">

# Scopular

A free, lightweight crosshair overlay for Windows, by **Opifex Studios**.

Design your own crosshair (lines, dot, outer lines, circle, outline, any colour, rotation), save as many as you like, and let Scopular switch automatically per game.

- **Pixel-exact designer** with a live zoomed preview. Your crosshair also updates on screen as you edit.
- **9 built-in crosshairs** to start from, plus New, Duplicate, Rename and Delete.
- **Per-game profiles.** Pick a crosshair for each game, or set a game to *Hide*. Scopular switches the moment the game is focused.
- **Global hotkeys:** on/off, next crosshair and previous crosshair (defaults: `Ctrl+Alt+F1`, `F2`, `F3`).
- **Multi-monitor:** primary screen, the screen the game is on, or a specific screen. Optional centring on a windowed game, and pixel nudges.
- **Tray app:** closing the window keeps the crosshair running. Optional start with Windows.
- Settings live in `%AppData%\Opifex\Scopular\config.json`.

## Plays fair with anti-cheat

Scopular is its own transparent, click-through, always-on-top window. It:

- never injects into or hooks a game, never reads or writes game memory, never touches game files;
- never changes your mouse or keyboard input;
- doesn't even open the game's process: it finds the focused game's name from a standard process-list snapshot.

It also **does not hide itself from screen capture or anti-cheat screenshots**, on purpose. Some games and tournament rules don't allow crosshair overlays at all. That's their call: add the game on the Games tab and set it to **Hide**. Using any overlay is at your own risk under each game's rules.

**Exclusive fullscreen:** no overlay can draw over a game running in true exclusive fullscreen. Use *Borderless* / *Windowed Fullscreen*. Scopular shows a tip if it thinks that's happening.

## Build

Requires Rust (stable) on Windows:

```
cargo build --release -p scopular
```

The exe lands in `target\release\Scopular.exe`. `cargo test --workspace` runs the tests (the core crate is platform-independent).

Layout:

- `crates/scopular-core`: crosshair model, renderer, presets, hotkey parsing, config (pure Rust, fully unit-tested)
- `crates/scopular`: the Windows app: Slint window (`ui/`), overlay engine (`overlay_win.rs`), OS helpers (`platform.rs`)

## Community

Questions, bugs, ideas: [Opifex Discord](https://discord.gg/u6D34HzhQx). For ages 13+.

## Licence

MIT. See [LICENSE](LICENSE). The Discord glyph is from [simple-icons](https://simpleicons.org) (CC0).
