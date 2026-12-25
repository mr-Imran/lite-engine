# Working on Lite Engine

Bugs and ideas are welcome as [issues](https://github.com/mr-Imran/lite-engine/issues). For a bug, please
tell your version of Windows, the graphics chips, how many screens there are and at which scaling, and
what you did before it happened.

## Before a pull request

```powershell
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Both run for every pull request as well. Tests that need a real taskbar are marked with `#[ignore]`.

## Trying it without touching your desktop

| Variable | What it does |
| --- | --- |
| `LITE_ENGINE_HOME` | Another folder for settings and library. |
| `LITE_ENGINE_DESKTOP` | The class of a window that stands in for the desktop. The taskbar is left alone then. |
| `LITE_ENGINE_TASKBAR` | The class of a window that stands in for the taskbar. |
| `LITE_ENGINE_LOOK` | Words that say how Windows seems to be set: `dark`, `light`, `still`, `solid`. |
| `LITE_ENGINE_SCALE` | Another scaling for numbers and panel, such as `1.5`. Only together with a stand-in. |
| `LITE_ENGINE_SCENES` | Where the programs for scenes are; otherwise `engine` next to `LiteEngine.exe`. |
| `LITE_ENGINE_SETUP_TRY` | A folder for everything the setup would put into Start, desktop and registry. |
| `LITE_ENGINE_VIDEOS` | A folder with videos that a test of the player decodes from start to end. |

`crates/player`, `crates/desktop`, `crates/service` and `crates/ui` have examples that start only this
part.

## How the code is meant to be

- **Decisions apart from Windows.** What can be decided without Windows is a plain function with a test,
  in `core` or in a module of its own, such as `player/src/clock.rs`.
- **Nothing runs without a reason.** Threads sleep until something happens. There are no timers that
  only look whether something is new, unless Windows does not tell it; then the reason is written there.
- **Files are the truth.** Window and service only share the files in the home folder, and a short
  message says that they were changed.
- **What was changed in Windows is put back**, also after a crash. Whoever hides or moves a part of the
  taskbar marks it first.
- **Measured, not guessed.** A change that is meant to make something faster says by how much, on what,
  and how it was measured.
- Comments say why, not what.

The program for scenes is a patch on top of another project, see [engine/README.md](engine/README.md).
Please bring improvements that are useful for everybody to we-layerd first.
