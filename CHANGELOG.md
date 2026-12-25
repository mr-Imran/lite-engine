# What is new

## 4.1.1

- The window no longer crashes when a widget is added with a click.
- The numbers on the taskbar, their panel, the glass, the islands and the dock have now been tried on
  the real taskbar of Windows 10.

## 4.1.0

**New**
- The load of the computer as small numbers on the taskbar, and a panel with graphs and details.
- Widgets in one new look: up to four sizes on a grid, glass in the colours of the wallpaper, dark or
  light. New are weather, batteries, world clock, dial, date, meters for one thing, and tasks.
- One set of colours, sizes and movements for everything. Movements can be interrupted, and go away if
  Windows has its animations off.
- The accent colour can come from the wallpaper.
- F12 shows what drawing costs, F11 makes all movements ten times slower. In the window and the panel.

**Better**
- Wallpapers and widgets are never asked about the mouse. Where no icons were above them, Windows could
  ask in circles, which cost half a core.
- Most moving widgets need about half as much of the processor as before. The one for the network needs
  more than before (1.7 % of a core instead of 0.3 %), since its graph moves without steps now.
- A very dark accent colour is lightened in dark windows, so that it can be seen.

**Not tested yet**
- Windows 11, and the numbers and the panel on a real taskbar. So far they ran on one made for tests.
- Computers with a battery, and Bluetooth devices that report their charge.

## 4.0.0

A new program from the ground up, in ten small parts instead of one large one.

**New**
- 14 widgets between the wallpaper and the icons, placed on a small copy of the screen.
- A light and a dark look that can follow Windows, with any accent colour.
- Every screen its own wallpaper, all the same, or one across all of them; wallpapers that take turns;
  one for the day and one for the night.
- Taskbar in five looks and three shapes, and a dock with growing icons, previews and menus.
- The Steam Workshop inside the window, and the scenes and web pages of Wallpaper Engine.
- Setup, updates with checked files, and removal, all without an administrator.
- Takes over wallpapers from Steam and from an older Lite Wallpaper, without copying them.

**Leaner**
- The window is a process of its own and is gone when it is closed.
- Videos go from the decoder through one small shader to the screen, without another copy. All changes
  of colours are one matrix, so they cost nothing.
- A still picture gives back its memory once it is shown.
- Widgets are only drawn as often as their movement needs, and rest when nobody can see them.

**Not tested yet**
- Windows 11, a taskbar at the side, scalings other than 100 %, HEVC videos.
- Signing in to Steam, downloads from the Workshop, and scenes with the files of Wallpaper Engine.
