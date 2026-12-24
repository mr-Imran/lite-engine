# Lite Engine

Living wallpapers for Windows that you forget are there: videos, GIFs, pictures, and the scenes and web
pages of Wallpaper Engine. With widgets on the desktop, a taskbar you can shape, and a dock whose icons
grow under the pointer.

![A desktop with clock, calendar, sky, meters and music](docs/pictures/desktop.jpg)

| | |
| --- | --- |
| ![The library, dark](docs/pictures/library-dark.png) | ![The library, light](docs/pictures/library-light.png) |
| ![Widgets are placed on a small copy of the screen](docs/pictures/widgets-dark.png) | ![Taskbar and dock](docs/pictures/taskbar-dark.png) |

## What it does

**Wallpapers**
- Videos (MP4, MOV, MKV, WebM, AVI, WMV), GIFs and pictures, decoded by the graphics chip.
- Scenes and web pages made for Wallpaper Engine, through [we-layerd](engine/README.md).
- Every screen its own, all the same, or one picture across all of them.
- Speed, brightness, contrast, saturation, colour, volume; four ways to fit the screen.
- Taking turns by time or at sign-in, or one wallpaper for the day and one for the night.
- The Steam Workshop to look around in, and links to other places with free wallpapers.

**Widgets**
- 14 of them: four clocks, calendar, sky, the day in percent, CPU, memory and graphics in three looks,
  network, a spectrum of what you hear, the song that is playing, and notes.
- You place them on a small copy of the screen, and choose size, card and colour.

**Taskbar and dock**
- Clear, blurred, glass or in one colour; whole, with round ends, or in separate pieces.
- Buttons at the left, in the middle, or a dock with growing icons, previews and menus.
- Nothing of Windows is replaced. Everything goes back when Lite Engine ends, even if it is killed.

**It stays out of the way**
- It stops when windows cover the desktop, in full-screen games, and for programs you name. When
  Windows saves battery, it shows half as many pictures.
- The window is a program of its own. When it is closed, it is gone.
- Updates come from the releases of this repository, are checked against their SHA-256, and are only
  installed when you say so.

## What it costs

Measured on Windows 10 with a Ryzen 7 5700G and an RTX 5060, with a silent H.264 video in 1920×1080 at
30 pictures per second on one screen. 100 % is one of the 16 threads at its base clock.

| | Processor | Memory |
| --- | --- | --- |
| The video is playing | 1.5 % | 98 MB in use, most of it for the decoder |
| The desktop is covered | below 0.1 % | |
| A still picture on two screens | below 0.1 % | 19 MB of its own |
| One moving widget | about 2 % | |
| The plain clock | 0.05 % | |

The graphics chip decodes the video, which keeps the video part of the 5700G busy for about 9 % of the
time, and its 3D part for about 6 %. On the RTX 5060 the 3D part has next to nothing to do.
`cargo run --release -p lite-player --example window` plays a video in a window of its own if you want
to measure it yourself.

## Installing

Get `LiteEngine-…-Setup.exe` from the [releases](https://github.com/mr-Imran/lite-engine/releases). It
installs for you alone and needs no administrator. `LiteEngine-….zip` works without installing: unpack
it and start `LiteEngine.exe`.

It needs Windows 10 or 11, 64 bit, and a graphics chip with DirectX 11. So far it is tested with
Windows 10 22H2. The programs are not signed, so Windows may ask before the first start.

**Good to know**
- HEVC and AV1 videos need the extensions from the Microsoft Store.
- Scenes need files that belong to Wallpaper Engine. Only those who own it on Steam have them, and
  only they can download from the Workshop. Videos and pictures need nothing of that.
- On Windows 11 the look of the taskbar can be changed less than on Windows 10: it is built differently
  there, and Lite Engine does not put code into the Explorer.
- Settings, library and pictures are in `%LOCALAPPDATA%\LiteEngine`. Removing Lite Engine leaves them.

## How it is built

One program, two faces: without words `LiteEngine.exe` opens the window, and with `--background` it is
the service that shows the wallpaper. They only share files, so each works without the other.

| Folder | What is in it |
| --- | --- |
| `crates/core` | Settings, library, rules for pausing, turns, releases. Knows nothing of Windows. |
| `crates/player` | Decodes and shows videos, GIFs and pictures. |
| `crates/desktop` | The place behind the icons, screens, and whether anybody can see them. |
| `crates/widgets` | Clocks, meters and the others, for the desktop and for previews. |
| `crates/bar` | Taskbar and dock. |
| `crates/scenes` | Projects of Wallpaper Engine, their engine, and the Workshop. |
| `crates/service` | Puts all of this together, and has the icon next to the clock. |
| `crates/ui` | The window, with its own small toolkit on Direct2D. |
| `crates/setup` | Installs, updates and removes. |
| `crates/app` | `LiteEngine.exe`. |
| `engine` | Where the program for scenes comes from, and the changes to it. |

To build it, you need [Rust](https://rustup.rs) 1.85 or newer and the C++ build tools of Visual Studio:

```powershell
cargo test --workspace                     # everything that can be tested without a desktop
cargo build --release -p lite-engine       # LiteEngine.exe, without scenes
tools\engine.ps1 -To build\engine          # the engine for scenes, from its sources
tools\package.ps1 -Engine build\engine     # setup, ZIP and checksums, in dist
```

[CONTRIBUTING.md](CONTRIBUTING.md) tells more, and [CHANGELOG.md](CHANGELOG.md) what is new.

## By whom, and under which licence

Made by Imran: [imrann.my.id](https://imrann.my.id), [@mr-imran](https://github.com/mr-imran).
Lite Engine is free software under the [GNU General Public License](LICENSE), version 2 or later.
Scenes and web pages are drawn by [we-layerd](https://github.com/Aromatic05/we-layerd) by Aromatic05,
under the same licence. [NOTICES.md](packaging/NOTICES.md) lists everything that comes with a release.

Wallpaper Engine is a product of its own makers, and Steam is a trademark of Valve Corporation. Lite
Engine has nothing to do with either of them.
