# The engine for scenes and web pages

Videos, pictures and GIFs are played by Lite Engine itself. Scenes and web pages that were made with
Wallpaper Engine need more than that, and for them Lite Engine starts a program of its own:
[we-layerd](https://github.com/Aromatic05/we-layerd) by Aromatic05, GPL-2.0-or-later. It only runs
while such a wallpaper is shown.

| File in `engine\` | Where it comes from |
| --- | --- |
| `we-layerd.exe`, `we-workshop-helper.exe` | we-layerd 0.3.2, commit `2000d026b07dba07af7055f49ed1f7cc42f69c6d`, with `lite-engine.patch` |
| `wallpaper-engine-renderer.dll` | [wallpaper-engine-renderer](https://github.com/Aromatic05/wallpaper-engine-renderer), unchanged from the Windows release v0.3.1 of we-layerd |
| `dxcompiler.dll`, `dxil.dll` | the DirectX Shader Compiler of Microsoft, from the same release |

`tools\engine.ps1` makes all of this from the sources: it gets the commit above, applies the patch,
builds both programs, and takes the three libraries out of the official release. Their checksums have
to be the ones in `SHA256SUMS.txt`, or it stops.

## What the patch changes

- every screen can be paused, limited in its pictures per second, sped up, muted and fitted for itself,
  and gets the options the user has chosen for a wallpaper;
- it takes over changes while it runs, so another wallpaper does not need a new start;
- it lies between the wallpaper and the icons of the desktop, where Lite Engine expects it;
- it uses its own name for its pipe (`liteengine`), so it does not get in the way of a we-layerd that
  is installed as well;
- web pages stop completely while they are paused.

Wallpaper Engine itself is a product of its own makers. Nothing of it is included, and scenes need the
files it comes with, which only those who own it have.
