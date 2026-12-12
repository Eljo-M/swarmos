# Interactive hands

[Innerscene's Posable anatomical right hand](https://www.innerscene.com/tools/library/3d-parts/posable-anatomical-right-hand-f6098b4f) is a MakeHuman/MPFB-derived, 16-bone hand released by Innerscene Corp under [CC0 1.0 Universal](https://creativecommons.org/publicdomain/zero/1.0/). The source [GLB](https://www.innerscene.com/api/library/posable-anatomical-right-hand-f6098b4f/download) also contains the dedication in its asset copyright field.

The SHA-256 of the 506,696-byte source GLB is `4e9a6219f4147f80fbd29cd4c349e1ae1d59d436d81822a0da8247984cb2d4e9`.

SwarmOS uses only the geometry. The finger joints were posed twice with the source skin weights, the wrist was trimmed and connected to a custom forearm, and the surfaces were welded and smoothed. The skin texture and other source metadata are omitted. The renderer reconstructs both key poses, interpolates the finger articulation, and lights the surface procedurally. There are no third-party runtime services or textures.

The geometry in `hand-data.js` is little-endian base64. Two unsigned 32-bit counts (vertices and triangle indices) are followed by six signed 16-bit coordinates per vertex (rest XYZ and change XYZ at 128 units per millimetre), then unsigned 16-bit triangle indices. Coordinates run from wrist toward fingertip along +X.
