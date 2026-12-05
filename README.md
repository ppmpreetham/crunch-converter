# Crunch Converter

A CloudConvert-style file converter that runs entirely in the browser. Native conversions are pure Rust compiled to WebAssembly. Video, and the audio formats that have no pure-Rust encoder, go through ffmpeg.wasm. Files never leave the device.

## Build and run

Requires Rust 1.88+, the `wasm32-unknown-unknown` target, `wasm-pack` and Node.

```sh
cd site
npm install
npm run wasm      # one release wasm per converter family into public/wasm/<family>
npm run build     # writes the format/route manifest from Rust, copies ffmpeg.wasm, builds the Astro site
npm run preview   # http://localhost:4321
```

The site is Astro. Each converter family (document, sheet, image, vector, archive, font, audio) is its own wasm module, built from `crates/wasm` with one Cargo feature. `crates/manifest` writes the format list and direct routes to `site/src/data/manifest.json`. The page uses that file to plan a conversion before it downloads anything: when there is no direct route it chains up to three converters, ranked by fewest steps, then fewest category changes, then fewest ffmpeg steps. It then downloads only the engines that plan needs and shows their progress. Video goes through ffmpeg.wasm, which is loaded on demand.

## Licensing

The project is MIT. The sfArk decoder (`crates/audio/src/sfark*`) is a port of sfArkLib. It is included in the default build with permission from the sfArk developer.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets   # pedantic, warnings are errors
cargo test --workspace
deslop-please
```

## Partial support

Every listed format has a reader. These read only part of the file:

| Format              | What is read                                                                           | What is not                                          |
| ------------------- | -------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| dwg                 | the embedded preview image (R13 to R2018)                                              | drawing entities; R2007 previews                     |
| dwf                 | the page thumbnail (DWF 6); DWFx is drawn as XPS                                       | W2D vector streams; pre-6 DWF                        |
| cdr                 | rectangles, ellipses, arcs, curves, fills and outlines (CDR 4 to X8), else the preview | text, palette colours (drawn grey), CDR 3 fills      |
| vsd                 | first page geometry, text and styles (Visio 2000 to 2013), else the thumbnail          | master/stencil shapes, formulas                      |
| eps, ps             | first page through a built-in PostScript interpreter                                   | clipping, dashes, font metrics, filtered images      |
| wmf, emf, cgm       | shapes, paths, text, bitmaps                                                           | clipping, hatch and pattern fills, EMF+ only records |
| xcf                 | all layers, masks, opacity and precisions                                              | blend modes other than normal                        |
| pcd                 | the 768×512 base image                                                                 | the higher Huffman-coded resolutions                 |
| djvu                | single and bundled documents, JB2, IW44, palettes                                      | indirect documents, Smmr masks                       |
| dmg                 | each partition as a raw image                                                          | files inside HFS+ or APFS; LZFSE chunks              |
| alz                 | stored and deflate entries                                                             | ALZip bzip2, encryption, split volumes               |
| lit, azw3, pdb      | unprotected books                                                                      | DRM-protected books                                  |
| lwp                 | body, frames and tables                                                                | table cells come after the body text                 |
| pages, key, numbers | body text, slides, table cells (iWork '13+ and '09 XML)                                | floating text boxes, grouped shapes                  |
| wpd, sdw, sda, pub  | text and headings                                                                      | layout, images                                       |
| sfark               | version 2                                                                              | version 1                                            |

Readers for dmg, alz, rz, cdr, vsd, dwg, dwf, xps, odg and cgm were checked against files built in the tests from the published layouts, not against files saved by the original applications.

## Other limits

- Document conversions keep headings, paragraphs, lists, code, quotes, tables and bold, italic or code text. Layout, images and page styles are not kept.
- PDFs written from text use the built-in Helvetica and Courier fonts, so characters outside Windows-1252 become `?`.
- Text inside SVG files is not rendered (no fonts are bundled).
- ttf and otf are both written as the same sfnt data; outlines are not converted between TrueType and CFF.
- Tar archives yield regular files only; symlinks and hardlinks are skipped.
- `crates/font/tests/fixtures/FiraMono-subset.ttf` is licensed under the SIL Open Font License. Other fixture folders record their sources in their own README.md.

## Website credits

- Icons and the logo glyph come from [Phosphor Icons](https://phosphoricons.com) (MIT).
- The loading spinner is a port of `Cascade` from [loading.dev](https://loading.dev/spinners/cascade) by Jakub Krehel (MIT).
