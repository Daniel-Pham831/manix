# manix play

An agent plays, tests and records a game. The game really draws, on the GPU, but has no window, no
Dock icon, no focus and no sound. Needs macOS and an editor build of the engine; movies also need ffmpeg.

```
manix play run <game> <scenario.toml>     play a file of commands, print one JSON report
manix play live <game>                    commands from stdin, one line of JSON for each
```

`<game>` is a manix game, or any folder with a `project.godot`. Between two commands the game stands
still, so thinking time never changes the result. Time moves at exactly 60 frames per game second.

A project is imported again only when a file that the engine imports has changed, so not after a new `.wasm`.
Several runs may start at once in one project: one imports, and the others wait for it. The next run imports
again if a file changed during the import, or if the import printed a warning or an error.

| Option | Use |
|---|---|
| `--out <folder>` | Where the report, `game.log`, pictures and movies go. A new temporary folder by default |
| `--size 1920x1080` | Any size, also larger than the screen |
| `--movie` | Make an MP4 with sound from each clip, or from the whole run if there is none |
| `--seed <n>` | Another round with the same steps |
| `--update-pictures` | Save new pictures instead of comparing |
| `--scene <res://...>` | Open this scene instead of the main one |
| `--limit <seconds>` | How long the game may be silent before it counts as hung. 60 by default |
| `-- <words>` | Passed to the game |

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Every step passed, there was no engine or script error, and the game confirmed its end and exited with 0 |
| 1 | The game failed. The report has the reason, and a picture and the state if the game still answered |
| 2 | The test could not run: no engine, a mistake in the scenario, no ffmpeg, a start that took too long |

A warning in the game's log does not fail a run. The report lists all of them, each one once, in
`data.warnings`, and a line has its own under `warnings`, also in `play live`. Look at them, or let your
script decide: a game that stops broken code and starts it again may say so only in a warning.

## Scenario

```toml
name = "first round"
size = "1080x1920"          # the project's own size by default

steps = """
seed 7
until screen == menu within 120
shot menu.png
clip start round
tap PlayButton
step 90
expect score == 0
clip end
"""

[pictures]                  # compared with pictures/<scenario>/menu.png, next to this file
"menu.png" = 0.001          # share of pixels that may change
```

A pixel counts as changed when a channel moves by more than 8 of 255. Pictures are compared only at
the scenario's own size and seed.

| Command | What |
|---|---|
| `state`, `get <value>` | Values, buttons on screen, and commands of the game |
| `tap <Name>`, `tap <Parent/Name>` | Touches a button, a 2D or 3D body or any other control, and proves that this node got the touch |
| `tap <x> <y>`, `drag <x> <y> <x2> <y2> over <frames>` | Touches a place, which proves nothing |
| `step <frames>`, `until <value> <op> <wanted> within <frames>` | Lets the game run |
| `expect <value> <op> <wanted>` | `==`, `!=`, `<`, `<=`, `>`, `>=` |
| `seed <n>` | Restarts the random numbers |
| `shot <file.png>`, `clip start <name>`, `clip end` | Pictures and movies |
| `camera <zoom> <x> <y> [over <frames>]`, `camera reset` | Puts a point in the middle: a place in the world in 2D, a point of the picture in 3D |
| `hud hide`, `hud show` | Shows or hides the interface |
| `game.<name> [words]` | The game's own commands |

A value is one the game offers, `perf.draw_calls`, `perf.nodes`, `perf.orphans`, `perf.memory_mb`, or
`/root/Node:property` for any property of any node.

`until` also waits for a value that is missing, because its node is not there yet. If it is still missing in
the last frame, the line fails and says so. `get` and `expect` do not wait.

### Waiting for a game that restarts inside the app

```
game.restart
until starts == 2 within 100000
until screen == menu within 100000
```

- Wait first for something only the new run has, here a count of starts that the game offers. The old run may
  still be there in the next frame, and `until screen == menu` alone would pass on it. Without such a value,
  wait until the old nodes are gone, with numbers that fit the game: `until perf.nodes < 40 within 100000`,
  then `until perf.nodes > 40 within 100000`.
- Give a very large limit. `manix play` draws frames as fast as the machine can, so half a second by the
  machine's clock, such as a splash, is a thousand frames or more, and another number each time. It costs
  nothing, because `until` ends in the first frame in which the value fits. For the same reason do not guess
  a `step` instead.

## What a game can add

Nothing is required. The part inside the game is one script that `manix` hands to the engine at start,
so it is never in the game's folder or in an export. It knows a game only by groups and method names,
which work the same from every language.

| In the game | Gives |
|---|---|
| Nodes in the group `manix_hud` | What `hud hide` hides |
| A node in the group `manix` with `manix_state() -> Dictionary` | Values for `get`, `until`, `expect` |
| ... with `manix_seed(seed: int)` | Its own random streams follow `seed` |
| ... with `manix_game_catch(args: Array)` | The command `game.catch`. It may return a value, a signal to wait for, `{"fail": "why"}`, or `{"tap": node}` to have that node touched for real |
| ... with `manix_camera(zoom: float, at: Vector2)`, `manix_hud(shown: bool)` | Replaces the built-in way |

For the same result every time, a game must read only game time, never the clock of the machine, and
take every random number from one seed, particles included.

## Limits

- The command answers for its own launches only. A game that opens a browser, writes the clipboard or
  speaks still does so, and a connected gamepad still reaches it. Keep such calls out of tests.
- It starts the game with `--script`, which replaces a main loop of the game's own.
- A recording holds 4 GB, about 9 minutes at 1080p. Its quality is `editor/movie_writer/video_quality`
  in `project.godot`; 0.95 is good for a trailer.
- Speed, heat and battery say nothing here. Measure them on a phone.
