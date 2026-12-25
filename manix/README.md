# manix

What manix adds to Godot. Nothing outside `manix/` and `docs-manix/` is changed, so new Godot
releases merge cleanly.

| Folder | What |
|---|---|
| `manix` | Script that builds and runs the command. Call it from anywhere. |
| `cli/` | The command, in Rust |
| `starter/` | The project that `manix new` copies |
| `test.sh` | All checks for the command, with one broken game for each kind of mistake. Needs ffmpeg |
| `PLAY.md` | How an agent plays, tests and records a game with `manix play` |

## First use

1. Install Rust 1.94 or later with [rustup](https://rustup.rs).
2. Build the editor: in a Python venv with `scons` and `zstandard`, run
   `scons platform=macos arch=arm64 target=editor vulkan=no accesskit=no angle=no scu_build=yes -j4`.
3. `manix/manix doctor` says what is missing for Android and iOS.
4. `manix/manix new ../my-game`, then read `AGENTS.md` in the new game.

Compiled files go to `~/Library/Caches/manix`. The `build`, `cli` and `out` folders there can be deleted at
any time. `android-sdk`, if you put one there, is not a cache.

| Variable | Default |
|---|---|
| `MANIX_GODOT` | `bin/godot.macos.editor.arm64` in this checkout |
| `MANIX_CACHE` | `~/Library/Caches/manix` |
| `MANIX_JOBS` | `4` |
| `ANDROID_NDK_ROOT` | newest NDK in the manix SDK folder, then Unity's |

The command supports macOS on Apple silicon only.
