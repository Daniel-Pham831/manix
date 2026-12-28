# manix

What manix adds to Godot. Nothing outside `manix/` is changed, so new Godot releases merge cleanly.

| Folder | What |
|---|---|
| `manix` | Script that builds and runs the command. Call it from anywhere. |
| `cli/` | The command, in Rust |
| `starter/` | The project that `manix new` copies: a native study that tests the command, not the start of a real game |
| `test.sh` | All checks for the command, with one broken game for each kind of mistake. Needs ffmpeg |
| `PLAY.md` | How an agent plays, tests and records a game with `manix play` |

## First use

1. Install Rust 1.94 or later with [rustup](https://rustup.rs).
2. Build the editor: in a Python venv with `scons` and `zstandard`, run
   `scons platform=macos arch=arm64 target=editor vulkan=no accesskit=no angle=no scu_build=yes -j4`.
3. `manix/manix doctor` says what is missing for Android and iOS.
4. `manix/manix play run <game> <scenario.toml>` plays any Godot project, see [PLAY.md](PLAY.md).

Compiled files go to `~/Library/Caches/manix`. The `build`, `cli` and `out` folders there can be deleted at
any time. `android-sdk`, if you put one there, is not a cache.

| Variable | Default |
|---|---|
| `MANIX_GODOT` | `bin/godot.macos.editor.arm64` in this checkout |
| `MANIX_CACHE` | `~/Library/Caches/manix` |
| `MANIX_JOBS` | `4` |
| `ANDROID_NDK_ROOT` | newest NDK in the manix SDK folder, then Unity's |

The command supports macOS on Apple silicon only.

## Do not start a real game with `manix new`

The starter is a native study. The tests of the command copy it and break it, and `check`, `test`, `run`, `shot`,
`inspect` and `export` work only on a project with its layout. All its code is a native library, which an app on
iOS or Android may not download, so it cannot be patched over the network. A real game starts from the manix
framework, where the logic of the game is a wasm module. The framework is not in this repository.

## Traps, and what the command does about them

| Trap | What `manix` does |
|---|---|
| Without a window on macOS, Godot exits with 0 even after errors | Reads the log and does not trust the exit code |
| Godot 4.8 crashes on exit when `--import` meets an extension for the first time | Lists it in `.godot/extension_list.cfg` before the import |
| Godot ignores a misspelt property in a scene without a word | `manix check` compares every name with the real classes |
| Two copies of a game that share a build folder get each other's results from Cargo | Keeps the code of each copy apart |
| On macOS an open editor keeps running the old Rust library after a build | Nothing. Restart the editor |

## A new Godot release

1. Merge the stable tag into `main`, never rebase. A shallow clone must reach back to the Godot tag that was
   merged last: while `git merge-base main <new tag>` prints nothing, run `git fetch --deepen=100`. Never use
   `--allow-unrelated-histories`, which turns every file that differs into a conflict. A 4.9 needs much more
   history, and a release of the `godot` crate that supports it.
2. Build the editor, and put its version into `starter/manix.toml`.
3. Run `test.sh`. `manix play` uses `--embedded`, an internal mode of the editor that may change with any release;
   the tests fail when a game then opens a window or takes the focus.
4. Install the export templates of the same version, and try an export.

## Licences

- Keep `LICENSE.txt`, `COPYRIGHT.txt`, `AUTHORS.md` and the copyright at the top of Godot's files.
- A released game shows the licences of Godot, of its third-party parts and of the Rust crates.
- `godot-rust` is under MPL 2.0: a game may stay closed, but a change to `godot-rust` itself has to be published.
- The [Godot trademark policy](https://godot.foundation/policies-and-procedures/trademark-policy) allows "made with
  Godot Engine". It does not allow a commercial engine that is named Godot, or Godot's logo as your own.
