# Third-party notices

onepaint includes code adapted from the projects below, each under its own
licence.

## spectral.js (MIT)

The spectral pigment-mixing model (pigment model 2) in
`crates/color/src/pigment/spectral.rs` and `crates/gpu/shaders/pigment.wgsl`
follows the method of [spectral.js](https://github.com/rvanwijnen/spectral.js)
3.0.0: linear sRGB built up from seven base reflectance curves, Kubelka-Munk
K/S mixing weighted by luminance, and CIE 1931 × D65 back to colour. It
includes the project's base spectra and colour-matching functions, rebinned
from 38 bands to 16. Changes: linear (not squared) mix weights, a reflectance
ceiling of 1, an exact-endpoint correction, 16 bands, and a WGSL port.

```
MIT License

Copyright (c) 2025 Ronald van Wijnen

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Pencil on Paper (CC0)

`apps/onepaint/assets/pencil-rasp.mp3`, the sound of the pencils when drawing
sounds are on, is cut from "Pencil on Paper" by Sahand11
(https://freesound.org/people/Sahand11/sounds/716975/), released under
Creative Commons 0 (https://creativecommons.org/publicdomain/zero/1.0/). No
attribution is required; we credit it with thanks. Changes: high-passed at
200 Hz, the silences between strokes removed, loudness evened out, mono.

## Symphonia (MPL-2.0)

The pencil recording is decoded with
[Symphonia](https://github.com/pdeljanov/Symphonia), used unmodified under the
Mozilla Public License 2.0 (https://mozilla.org/MPL/2.0/). Its source is at
that address.

## photocraft (MIT)

`theme.rs`, `icons.rs` and `widgets.rs` in `crates/ui_kit/src/` are adapted
from [photocraft](https://github.com/storytold/photocraft)
(`crates/ui-egui/src/`), which is offered under MIT or Apache-2.0. onepaint
uses it under the MIT licence.

```
MIT License

Copyright (c) 2026 ArtCraft Team and the PhotoCraft contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
