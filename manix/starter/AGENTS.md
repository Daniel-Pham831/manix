# Rules for agents

This game runs on manix, a Godot 4.8 fork. Work from the command line; you do not need the editor.
`manix` below means the `manix/manix` script in the engine checkout.

## The loop

1. Change the code.
2. `manix check` until it prints `"ok": true`.
3. `manix test`.

Do not call work finished before both pass. Every command prints one JSON report and exits 0 only
when all is well. Never judge the engine by its own exit code: on macOS it is 0 even after errors.

## Where code goes

| Place | What |
|---|---|
| `crates/rules` | All game rules, in plain Rust. No `godot` dependency, no clock, no hidden randomness: pass them in. Test with `#[test]`. |
| `crates/game` | The thin layer that connects rules to Godot nodes. No rules here. How this layer works is still being decided, so keep it small. |
| `godot/` | Project settings, scenes, assets, and scene tests in `tests/scenes.toml`. |
| `play/` | Scenarios for `manix play`: the game played through real touches, from the outside. |

## Types are the blueprint

- Make wrong states impossible: a newtype for each kind of number, an enum for each set of choices.
- Turn raw input into those types once, at the edge, with `TryFrom`. Handle the error there.
- Match every enum case. Do not use `_` for enums; a new case must break the build until it is handled.
- Do not silence a lint to get past `manix check`. If one is wrong here, use `#[expect(..., reason = "...")]`.
- Report bad scene data with `godot_error!`, so that `manix check` sees it.

GDScript is not allowed unless Rust cannot do the job. Then list the file and the reason in `manix.toml`.

## Splash, icon and licence

- `godot/brand/splash.png` is the one splash: 2048 x 2048, transparent around the picture. The iOS launch screen and the
  engine's start both show it, fitted to the short side, over `boot_splash/bg_color`. It is empty now; replace it.
- After a change of that color, make `godot/brand/android/plain.png` the same color. Android shows only the color.
- `manix check` fails if Godot's own splash or icon would be used, also when a setting is only left out.
- Godot's licence must be readable in the app, for example from the settings: `Engine::singleton().get_license_text()`.
  A logo is not needed.

## Commands

| Command | Use |
|---|---|
| `manix check` | Compiler, clippy, missing files, classes, properties and signals in scenes, engine errors |
| `manix test` | `cargo test`, then the scene tests in the real engine |
| `manix inspect [--node /root/Main]` | Node tree or one node's properties from a running game |
| `manix play run . play/three_taps.toml` | Play the game by a file of commands. `manix play live .` takes them from stdin |
| `manix shot out.png` | Picture of the game |
| `manix run --seconds 5` | Run without a window, and get the log |
| `manix export android` or `ios` | APK, or Xcode project, in `build/` |
| `manix doctor` | What this machine lacks |

Good to know:

- Nothing here opens a window, takes focus or makes a sound, except `manix run --window`, which is for people.
- `manix play` exits 0 if the game passed, 1 if it failed, and 2 if the test itself could not run.
- Plain `cargo test -p rules` also works. For the rest use `manix`, which shares compiled code between games.
- After a Rust change, restart an open editor. On macOS it keeps running the old library.
- `check` opens each scene alone for half a second, so every scene must be able to open by itself.
- A released game must show the licences of Godot, its parts and the Rust crates. This starter does not do it yet.
