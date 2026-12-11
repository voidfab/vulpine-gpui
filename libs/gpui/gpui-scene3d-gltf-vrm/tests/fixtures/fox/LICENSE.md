# Fox.glb: Khronos glTF sample model "Fox"

`Fox.glb` is byte for byte the Khronos Group's sample model, fetched from
https://github.com/KhronosGroup/glTF-Sample-Assets (`Models/Fox/glTF-Binary/Fox.glb`, fetched on or before 2026-10-31,
the day it was added here), sha256 `d97044e701822bac5a62696459b27d7b375aada5de8574ed4362edbba94771f7`, 162,852 bytes. It
is this crate's rigged test fixture: one skin of 24 joints and three clips (Survey, Walk, Run) that the `glb` reader
keeps and the `meshy` scene plays. The sha256 pins the bytes: any revision of the sample repository that carries this
file carries these bytes, so no commit is named.

Its licences, as the sample's LICENSE.md and the file's own `asset.copyright` give them:

- The model, by PixelMannen (https://opengameart.org/content/fox-and-shiba): CC0 1.0 Universal
  (https://creativecommons.org/publicdomain/zero/1.0/legalcode).
- The rigging and animation, by @tomkranis
  (https://sketchfab.com/3d-models/low-poly-fox-by-pixelmannen-animated-371dea88d7e04a76af5763f2a36866bc): Creative
  Commons Attribution 4.0 International (https://creativecommons.org/licenses/by/4.0/legalcode).
- The conversion to glTF, by @AsoboStudio with @scurest
  (https://github.com/KhronosGroup/glTF-Sample-Models/pull/150#issuecomment-406300118): Creative Commons Attribution
  4.0 International.

Redistributed unchanged under those terms, with this attribution. bevy_hanabi's `assets/Fox.glb` (163 KB) is a
re-export of the same model with different node and buffer-view bytes; it is not the file used here.
