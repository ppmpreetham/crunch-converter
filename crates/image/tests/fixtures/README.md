# Image test fixtures

All files here were generated for this project; none come from third-party documents.
They are released under the repository's MIT license.

## DjVu

Source pictures were drawn with ImageMagick 7.1.2 (gradients and simple shapes), then encoded with
DjVuLibre 3.5.29/3.5.30 command line tools. Each `.png` is the reference render made by DjVuLibre's
`ddjvu -format=ppm -page=N` and converted losslessly to PNG.

| File | Made with | Content |
| --- | --- | --- |
| `photo.djvu` | `c44 photo.ppm` | colour IW44 background, three progressive BG44 chunks |
| `gray.djvu` | `c44 gray.pgm` | grayscale IW44 background |
| `mask.djvu` | `cjb2 mask.pbm` | JB2 bilevel page (Sjbz only) |
| `lossy.djvu` | `cjb2 -lossy mask.pbm` | JB2 page with shape matching |
| `compound.djvu` | `djvumake INFO=241,131,300 Sjbz=mask.jb2 PPM=compound.ppm` | Sjbz + FG44 (red 6) + BG44 (red 3) |
| `palette.djvu` | `djvumake ... Sjbz=mask.jb2 "FGbz=#ff0000:0,0,120,131#0000ff:120,0,121,131"` | Sjbz + FGbz palette (BZZ) + white BG44 |
| `multi.djvu` | `djvm -c multi.djvu mask.djvu photo.djvu compound.djvu` | bundled DJVM, three pages |
| `shared.djvu` | small C++ program against libdjvulibre's `JB2Dict`/`JB2Image` encoders, assembled with `djvm -c` | two pages that INCL one shared Djbz dictionary, including refined and copied shapes |

`shared.png` and `shared-2.png` are pages 1 and 2 of `shared.djvu`; page 3 of `multi.djvu` renders
identically to `compound.png`.

PCD, XCF and CBC inputs are synthesized inside the tests with byte builders.
