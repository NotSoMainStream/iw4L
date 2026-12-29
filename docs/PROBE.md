# Mission probes

A probe starts a mission, plays a few steps and says what happened. It runs the
installed game data through a normal build, by default without a window and
faster than real time, with throwaway account, profile and settings files.

```bash
cargo xtask probe run my-mission.probe            # one file, or a folder of them
cargo xtask probe survey campaign --seconds 30    # every mission, faults ranked
cargo xtask probe survey invasion,gulag --starts  # and every checkpoint in them
cargo xtask probe compare <before> <after>        # what broke, what got better
```

Options: `--bin PATH` (default `target/play/iw4l`), `--out DIR` (default
`target/probe/<time>`), `--jobs N` (default 2, about 3.5 GB of memory each),
`--window` to watch, `--against DIR` to compare with an earlier run. `run` fails
when a check fails. Results are `report.md`, `results.tsv` and one folder per run
with `events.tsv`, `engine.log` and `output.txt`.

## A probe file

One step per line, `#` starts a comment line. Times are mission seconds.

| line | effect |
|---|---|
| `mission invasion` | the zone; `iw4:` is assumed. Only campaign and Spec Ops scripts are recorded in full |
| `start helis` | begin at a checkpoint the mission script defines |
| `wait 5` | let the mission run |
| `until flag_name 40` | wait for a level notify or flag; giving up fails the run |
| `shot name` | screenshot; the run gets a window and real time |
| `window`, `may-fail` | show the game; allow a failed mission or a dead player |
| `probe hurt mi28 5000` | damage vehicles whose type contains the word |
| `probe kill axis` | kill every living soldier of that side |
| `probe aim mi28`, `probe aim off` | keep the view on that vehicle |
| anything else | a console command: `god`, `tp`, `hold +attack`, `littlebird` |

`expect` lines are checked at the end, in any order: `event NAME [before SECONDS]`,
`no-event NAME`, `trigger NAME`, `vehicle TYPE`, `destroyed TYPE`, `moved UNITS`,
`mission NAME` (the next level loads), `log TEXT`, `no-log TEXT`, `errors MOST`.
Every run also checks that the player spawned and stayed alive, every step ran,
nothing crashed and the mission was not failed.

## Inside the game

`script/host/probe.rs` writes level notifies, triggers, script errors, checkpoints
and a report each second. `IW4L_PROBE=<file>` names the file and allows the `probe`
command and `wait notify`. A plain start of the menu or a map also records, beside
its log as `iw4l-artifacts/logs/<log>.play.tsv`; the newest 20 are kept.
`IW4L_LOG` without `IW4L_PROBE` turns recording off. `IW4L_HEADLESS=1` runs `map`
without a window; with `IW4L_FAST_TICK=1` steps follow each other without waiting.
Pictures, sound and frame rate need `--window`; without sound a spoken line
counts as finished after 2 s. An idle player sees only the start
of a mission, so a clean survey does not mean a mission can be finished.
