**This project is a native study that tests the `manix` command. Its code cannot be patched over the network. A real game starts from the manix framework, not from here.**

# Rules for agents

This project runs on manix, a Godot 4.8 fork. Work from the command line; you do not need the editor.
`manix` below means the `manix/manix` script in the engine checkout.

## The loop

1. Change the code.
2. `manix check` until it prints `"ok": true`.
3. `manix test`.

`manix check` begins with `python3 tools/rules/check.py`, which also runs by itself after every edit by Claude Code.
Do not call work finished before both pass. Every command prints one JSON report and exits 0 only
when all is well. Never judge the engine by its own exit code: on macOS it is 0 even after errors.

## Where code goes

| Place | What |
|---|---|
| `crates/rules` | All game rules, in plain Rust. No `godot` dependency, no clock, no hidden randomness: pass them in. Test with `#[test]` |
| `crates/game` | The thin layer that connects rules to Godot nodes. No rules here, so keep it small |
| `godot/` | Project settings, scenes, assets, and scene tests in `tests/scenes.toml` |
| `play/` | Scenarios for `manix play`: the game played through real touches, from the outside |
| `tools/rules` | The checker of this page. A rule that is wrong gets changed there, with an example in `examples.py` |

A Rust file is `src/<feature>_<kind>.rs`: `session_core.rs` has `SessionCore`. When a feature needs more files it is a folder,
`src/<feature>/<job>_<kind>.rs`, with a `mod.rs`. `lib.rs` and `mod.rs` only declare and re-export.

- **Small types live with their owner.** `EventData` and `GoalData` are in `session_core.rs`. The end of a type's name tells its job, wherever it lives.
- **A `_data` file has a reason:** several features use it, or it is saved, sent or tuned.
- **No file under 40 lines beside its owner,** and no folder for one file and its test. A `_node` or `_bridge` stands alone.
- **What always changes together is one feature.** A second `_core` in it is right only for a separate job with a state of its own.

The kind says what a file may do:

| Suffix | Job | May use |
|---|---|---|
| `_core` | Rules and decisions, in `crates/rules` | `_core`, `_data` |
| `_data` | Types for input, settings and events. Checks, and reading text into an enum, but no other behaviour | `_data` |
| `_node` | A Godot class. Hands input to the core it owns and turns its events into signals. Decides nothing | `_core`, `_data`, `godot` |
| `_bridge` | Carries values over a border Rust cannot check. The only home of `unsafe` and of `static`. Its type drops the suffix | `_bridge`, `_core`, `_data`, `godot` |
| `_tool` | A command on the developer's machine | everything |
| `_test` | Tests, beside what they test | everything |

I want to add something. Where does it go?

| What | Where |
|---|---|
| A rule | The `_core` it belongs to, with a test. What the outside has to react to is a variant of an event, a type that ends in `Data` |
| Something to see | A scene in `godot/`, and a `_node` if it needs code. It shows what the events say |
| A number a designer tunes | An `#[export]` of the `_node`, checked once into a type that ends in `Data` |
| Something from the system | A `_bridge` with a safe function |

## The other rules

| Rule | Reason |
|---|---|
| No comments, in any language, not even doc comments | An agent uses one to justify a wrong fix, and nothing fails when it goes stale. A name, a type, a test, an error message or a page in `docs` can hold what it said |
| 600 lines for a file, 60 for a function | Split a file by job, never by line count |
| No pieces: a small file beside its owner, a second `_data` in a folder, or a second `_core` without a state | Small pieces hide how a feature works |
| No wildcard arm over an enum of the rules | A new event has to be answered everywhere, and the compiler makes the list |
| No behaviour chosen by comparing a name or an id | A new or misspelt name falls through in silence. Read the text into an enum once, in `read` of a type that ends in `Data` |
| No `allow` and no `expect` attribute, no `unwrap`, no `unsafe` or global state outside a `_bridge` | Each hides a fault from the person who has to find it |
| No sleeping, delayed retry or counting of frames | It hides that nobody says when the other thing is ready |
| The same 28 words of code never twice | A fix in one of them leaves the other wrong |
| No `use x::*` outside tests and bridges | Nobody can tell what the file uses |

## Types are the blueprint

- Make wrong states impossible: a newtype for each kind of number, an enum for each set of choices.
- Turn raw input into those types once, at the edge, with `TryFrom`. Handle the error there.
- Report bad scene data with `godot_error!`, so that `manix check` sees it.

GDScript is not allowed unless Rust cannot do the job. Then list the file and the reason in `manix.toml`, which
also says which engine the game is made for:

```toml
[[gdscript]]
path = "res://example.gd"
reason = "why Rust cannot do it"
```

## Scene tests

`godot/tests/scenes.toml` is run by `manix test` in the real engine. Node paths start at the scene root.

| Step | Meaning |
|---|---|
| `{ call = "method", on = "Node/Path", args = [1] }` | Calls a `#[func]` method |
| `{ expect = "property", on = ".", equals = 1 }` | Waits up to `within_seconds`, 5 by default |
| `{ picture = "name.png", tolerance = 0.001 }` | The share of pixels that may change; save it with `--update-pictures` |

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
