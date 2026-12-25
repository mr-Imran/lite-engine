# What is in here, and by whom

Lite Engine is made by Imran (https://imrann.my.id, https://github.com/mr-imran). It is free software
under the GNU General Public License, version 2 or later; the text is in `LICENSE.txt`. Its sources are
at https://github.com/mr-Imran/lite-engine, under the tag with the number of this version.

## The folder `engine`

These are separate programs that are only started for scenes and web pages:

- `we-layerd.exe` and `we-workshop-helper.exe` are we-layerd by Aromatic05
  (https://github.com/Aromatic05/we-layerd), GPL-2.0-or-later, commit
  2000d026b07dba07af7055f49ed1f7cc42f69c6d, with changes. The changes are the file
  `engine/lite-engine.patch` in the sources of Lite Engine, and `tools/engine.ps1` there builds both
  programs from the original sources and this patch.
- `wallpaper-engine-renderer.dll` is by Aromatic05
  (https://github.com/Aromatic05/wallpaper-engine-renderer), GPL-2.0-or-later, unchanged from the
  Windows release v0.3.1 of we-layerd.
- `dxcompiler.dll` and `dxil.dll` are the DirectX Shader Compiler by Microsoft
  (https://github.com/microsoft/DirectXShaderCompiler), from the same release.

If you cannot get the sources of these programs from the addresses above, open an issue at
https://github.com/mr-Imran/lite-engine/issues, and you get them for at least three years after this
version.

## Libraries

The libraries in Rust that these programs are made with are listed in `LIBRARIES.txt`, with their
licences and where to find them.

## Weather

The weather is by Open-Meteo.com (https://open-meteo.com), under CC BY 4.0
(https://creativecommons.org/licenses/by/4.0/). It is only asked for a town that the user has chosen.

## Names

Wallpaper Engine is a product of its own makers, and Steam is a trademark of Valve Corporation.
Lite Engine has nothing to do with either of them, and nothing of Wallpaper Engine is in here.
