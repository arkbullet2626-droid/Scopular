<img src="assets/logo/scopular-wordmark.svg" alt="Scopular by Opifex Studios" width="517">

# Scopular

A free, lightweight crosshair overlay for Windows, by **Opifex Studios**.

Pick a crosshair from the library or draw your own pixel by pixel, save as many as you like, and let Scopular switch automatically per game.

- **Draw your own, pixel by pixel.** Click to turn pixels on or off, drag to draw, with mirroring and undo. Canvas from 8 to 64 px.
- **Or build it from shapes:** lines, dot, outer lines, circle, outline, any colour, rotation. Any shape can be turned into pixels.
- **Or use your own PNG.** Drop it on the window, then set its size, colour, opacity and outline. It's kept inside your settings, so the original file can move.
- **24 ready-made crosshairs** in the library, plus as many of your own as you like.
- **Share codes.** Copy any crosshair as a short line of text and paste it to a friend. You can also import crosshair codes from Valorant and CS2.
- **Per-game profiles.** Pick a crosshair for each game, or set a game to *Never show*. Scopular switches the moment the game is focused.
- **Hide while aiming.** Optional, per game: the crosshair disappears while you hold the right mouse button and comes back when you let go.
- **Global hotkeys:** on/off, next crosshair and previous crosshair (defaults: `Ctrl+Alt+F1`, `F2`, `F3`).
- **Multi-monitor:** primary screen, the screen the game is on, or a specific screen. Optional centring on a windowed game, and pixel nudges.
- **Tray app:** closing the window keeps the crosshair running. Optional start with Windows.
- Settings live in `%AppData%\Opifex\Scopular\config.json`.

## Plays fair with anti-cheat

Scopular is its own transparent, click-through, always-on-top window. It:

- never injects into or hooks a game, never reads or writes game memory, never touches game files;
- never changes your mouse or keyboard input;
- checks whether the right mouse button is down only while a game set to *Hide while aiming* is in front, with no mouse hook;
- doesn't even open the game's process: it finds the focused game's name from a standard process-list snapshot.

It also **does not hide itself from screen capture or anti-cheat screenshots**, on purpose. Some games and tournament rules don't allow crosshair overlays at all. That's their call: add the game on the Games tab and set it to **Never show**. Using any overlay is at your own risk under each game's rules.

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

MIT. See [LICENSE](LICENSE). The Discord glyph is from [simple-icons](https://simpleicons.org) (CC0). The app uses the [Manrope](https://github.com/googlefonts/manrope) font, under the [SIL Open Font License](assets/fonts/OFL.txt).

<a href="https://slint.dev"><img src="assets/made-with-slint.svg" alt="Made with Slint" width="130"></a>
