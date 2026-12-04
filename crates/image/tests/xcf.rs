use std::io::Write;

use crunch_core::Format;
use crunch_image::convert;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use image::{RgbaImage, load_from_memory};

const TILE: usize = 64;

#[derive(Clone, Copy)]
enum Packing {
    Raw,
    Rle,
    Zlib,
}

struct Layer {
    width: usize,
    height: usize,
    kind: u32,
    offset: (i32, i32),
    opacity: u32,
    visible: bool,
    pixels: Vec<u8>,
    mask: Option<Vec<u8>>,
}

struct Image {
    version: [u8; 4],
    width: usize,
    height: usize,
    base: u32,
    precision: Option<u32>,
    packing: Packing,
    colormap: Vec<[u8; 3]>,
    layers: Vec<Layer>,
}

struct Writer {
    bytes: Vec<u8>,
    wide: bool,
}

impl Writer {
    fn word(&mut self, value: u32) {
        self.bytes.extend(value.to_be_bytes());
    }

    fn size(&mut self, value: usize) {
        self.word(u32::try_from(value).unwrap_or(0));
    }

    fn slot(&mut self) -> usize {
        let at = self.bytes.len();
        self.bytes.extend(if self.wide {
            &[0u8; 8][..]
        } else {
            &[0u8; 4][..]
        });
        at
    }

    fn fill(&mut self, slot: usize) {
        let value = self.bytes.len();
        if self.wide {
            self.bytes[slot..slot + 8]
                .copy_from_slice(&u64::try_from(value).unwrap_or(0).to_be_bytes());
        } else {
            self.bytes[slot..slot + 4]
                .copy_from_slice(&u32::try_from(value).unwrap_or(0).to_be_bytes());
        }
    }

    fn property(&mut self, kind: u32, payload: &[u8]) {
        self.word(kind);
        self.size(payload.len());
        self.bytes.extend(payload);
    }

    fn name(&mut self, name: &str) {
        self.size(name.len() + 1);
        self.bytes.extend(name.as_bytes());
        self.bytes.push(0);
    }

    fn hierarchy(
        &mut self,
        width: usize,
        height: usize,
        bpp: usize,
        pixels: &[u8],
        packing: Packing,
    ) {
        self.size(width);
        self.size(height);
        self.size(bpp);
        let level = self.slot();
        self.slot();
        self.fill(level);
        self.size(width);
        self.size(height);
        let (columns, rows) = (width.div_ceil(TILE), height.div_ceil(TILE));
        let slots: Vec<usize> = (0..columns * rows).map(|_| self.slot()).collect();
        self.slot();
        for (index, slot) in slots.into_iter().enumerate() {
            self.fill(slot);
            let (column, row) = (index % columns, index / columns);
            let tile_width = TILE.min(width - column * TILE);
            let tile_height = TILE.min(height - row * TILE);
            let tile: Vec<u8> = (0..tile_height)
                .flat_map(|y| {
                    let start = ((row * TILE + y) * width + column * TILE) * bpp;
                    pixels[start..start + tile_width * bpp].to_vec()
                })
                .collect();
            let encoded = encode(&tile, bpp, packing);
            self.bytes.extend(encoded);
        }
    }
}

fn encode(tile: &[u8], bpp: usize, packing: Packing) -> Vec<u8> {
    match packing {
        Packing::Raw => tile.to_vec(),
        Packing::Zlib => {
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            let _ = encoder.write_all(tile);
            encoder.finish().unwrap_or_default()
        }
        Packing::Rle => (0..bpp)
            .flat_map(|plane| {
                let stream: Vec<u8> = tile.iter().skip(plane).step_by(bpp).copied().collect();
                run_length(&stream)
            })
            .collect(),
    }
}

fn run_length(stream: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    let mut index = 0;
    while index < stream.len() {
        let run = stream[index..]
            .iter()
            .take_while(|byte| **byte == stream[index])
            .count();
        if run >= 3 {
            let run = run.min(127);
            output.extend([u8::try_from(run - 1).unwrap_or(0), stream[index]]);
            index += run;
        } else {
            let count = (stream.len() - index).min(100);
            output.push(u8::try_from(256 - count).unwrap_or(0));
            output.extend(&stream[index..index + count]);
            index += count;
        }
    }
    output
}

fn build(image: &Image) -> Vec<u8> {
    let mut writer = Writer {
        bytes: Vec::new(),
        wide: image.version.as_slice() >= b"v011".as_slice() && image.version != *b"file",
    };
    writer.bytes.extend(b"gimp xcf ");
    writer.bytes.extend(image.version);
    writer.bytes.push(0);
    writer.size(image.width);
    writer.size(image.height);
    writer.word(image.base);
    if let Some(precision) = image.precision {
        writer.word(precision);
    }
    let packing = match image.packing {
        Packing::Raw => 0,
        Packing::Rle => 1,
        Packing::Zlib => 2,
    };
    writer.property(17, &[packing]);
    if !image.colormap.is_empty() {
        let mut payload = u32::try_from(image.colormap.len())
            .unwrap_or(0)
            .to_be_bytes()
            .to_vec();
        payload.extend(image.colormap.iter().flatten());
        writer.property(1, &payload);
    }
    writer.property(0, &[]);
    let slots: Vec<usize> = image.layers.iter().map(|_| writer.slot()).collect();
    writer.slot();
    writer.slot();
    let depth = image
        .precision
        .map_or(1, |precision| match precision / 100 {
            2 | 5 => 2,
            6 | 3 => 4,
            _ => 1,
        });
    for (layer, slot) in image.layers.iter().zip(slots) {
        writer.fill(slot);
        writer.size(layer.width);
        writer.size(layer.height);
        writer.word(layer.kind);
        writer.name("layer");
        writer.property(6, &layer.opacity.to_be_bytes());
        writer.property(8, &u32::from(layer.visible).to_be_bytes());
        let mut offsets = layer.offset.0.to_be_bytes().to_vec();
        offsets.extend(layer.offset.1.to_be_bytes());
        writer.property(15, &offsets);
        writer.property(0, &[]);
        let hierarchy = writer.slot();
        let mask = writer.slot();
        writer.fill(hierarchy);
        let channels = match layer.kind {
            0 => 3,
            1 => 4,
            2 | 4 => 1,
            _ => 2,
        };
        let component = if image.base == 2 { 1 } else { depth };
        writer.hierarchy(
            layer.width,
            layer.height,
            channels * component,
            &layer.pixels,
            image.packing,
        );
        if let Some(pixels) = &layer.mask {
            writer.fill(mask);
            writer.size(layer.width);
            writer.size(layer.height);
            writer.name("mask");
            writer.property(0, &[]);
            let hierarchy = writer.slot();
            writer.fill(hierarchy);
            writer.hierarchy(layer.width, layer.height, depth, pixels, image.packing);
        }
    }
    writer.bytes
}

fn decode(image: &Image) -> Option<RgbaImage> {
    convert(&build(image), Format::Xcf, Format::Png)
        .ok()
        .and_then(|png| load_from_memory(&png).ok())
        .map(|image| image.to_rgba8())
}

fn solid(width: usize, height: usize, pixel: &[u8]) -> Vec<u8> {
    pixel.repeat(width * height)
}

fn two_layers(version: [u8; 4], precision: Option<u32>, packing: Packing) -> Image {
    let (width, height) = (70, 66);
    let background: Vec<u8> = (0..width * height)
        .flat_map(|index| {
            let (x, y) = (index % width, index / width);
            [
                u8::try_from(x * 3).unwrap_or(0),
                u8::try_from(y * 3).unwrap_or(0),
                40,
            ]
        })
        .collect();
    Image {
        version,
        width,
        height,
        base: 0,
        precision,
        packing,
        colormap: Vec::new(),
        layers: vec![
            Layer {
                width: 30,
                height: 20,
                kind: 1,
                offset: (50, 60),
                opacity: 255,
                visible: true,
                pixels: solid(30, 20, &[0, 0, 255, 255]),
                mask: None,
            },
            Layer {
                width: 30,
                height: 20,
                kind: 1,
                offset: (10, 5),
                opacity: 128,
                visible: true,
                pixels: solid(30, 20, &[255, 0, 0, 255]),
                mask: Some(
                    (0..600)
                        .map(|index| if index % 30 < 15 { 255 } else { 0 })
                        .collect(),
                ),
            },
            Layer {
                width: 70,
                height: 66,
                kind: 1,
                offset: (0, 0),
                opacity: 255,
                visible: false,
                pixels: solid(70, 66, &[0, 255, 0, 255]),
                mask: None,
            },
            Layer {
                width,
                height,
                kind: 0,
                offset: (0, 0),
                opacity: 255,
                visible: true,
                pixels: background,
                mask: None,
            },
        ],
    }
}

fn check_two_layers(image: Option<RgbaImage>) {
    let image = image.unwrap_or_default();
    assert_eq!(image.dimensions(), (70, 66));
    assert_eq!(image.get_pixel(65, 1).0, [195, 3, 40, 255]);
    let blended = image.get_pixel(12, 7).0;
    assert!(
        blended[0].abs_diff(146) <= 1 && blended[1].abs_diff(10) <= 1,
        "{blended:?}"
    );
    assert_eq!(image.get_pixel(30, 7).0, [90, 21, 40, 255]);
    assert_eq!(image.get_pixel(55, 63).0, [0, 0, 255, 255]);
}

#[test]
fn composites_visible_layers_with_opacity_and_masks() {
    for (version, precision, packing) in [
        (*b"v011", Some(150), Packing::Rle),
        (*b"v003", None, Packing::Zlib),
        (*b"v001", None, Packing::Raw),
    ] {
        check_two_layers(decode(&two_layers(version, precision, packing)));
    }
}

#[test]
fn reads_high_precision_pixels() {
    let single = |precision: u32, pixel: &[u8]| Image {
        version: *b"v012",
        width: 3,
        height: 2,
        base: 1,
        precision: Some(precision),
        packing: Packing::Zlib,
        colormap: Vec::new(),
        layers: vec![Layer {
            width: 3,
            height: 2,
            kind: 2,
            offset: (0, 0),
            opacity: 255,
            visible: true,
            pixels: pixel.repeat(6),
            mask: None,
        }],
    };
    let gray = |image: Option<RgbaImage>| image.map(|image| image.get_pixel(1, 1).0[0]);
    assert_eq!(gray(decode(&single(250, &[0x80, 0x00]))), Some(128));
    assert_eq!(gray(decode(&single(200, &[0x80, 0x00]))), Some(188));
    assert_eq!(gray(decode(&single(650, &0.25f32.to_be_bytes()))), Some(64));
    assert_eq!(
        gray(decode(&single(350, &[0xff, 0xff, 0xff, 0xff]))),
        Some(255)
    );
}

#[test]
fn reads_indexed_and_grayscale_images() {
    let indexed = Image {
        version: *b"v003",
        width: 4,
        height: 1,
        base: 2,
        precision: None,
        packing: Packing::Rle,
        colormap: vec![[10, 20, 30], [200, 100, 50]],
        layers: vec![Layer {
            width: 4,
            height: 1,
            kind: 5,
            offset: (0, 0),
            opacity: 255,
            visible: true,
            pixels: vec![0, 255, 1, 255, 1, 0, 0, 255],
            mask: None,
        }],
    };
    let image = decode(&indexed).unwrap_or_default();
    assert_eq!(image.get_pixel(0, 0).0, [10, 20, 30, 255]);
    assert_eq!(image.get_pixel(1, 0).0, [200, 100, 50, 255]);
    assert_eq!(image.get_pixel(2, 0).0[3], 0);
    let gray = Image {
        version: *b"file",
        width: 2,
        height: 2,
        base: 1,
        precision: None,
        packing: Packing::Raw,
        colormap: Vec::new(),
        layers: vec![Layer {
            width: 2,
            height: 2,
            kind: 2,
            offset: (0, 0),
            opacity: 255,
            visible: true,
            pixels: vec![0, 64, 128, 255],
            mask: None,
        }],
    };
    let image = decode(&gray).unwrap_or_default();
    assert_eq!(image.get_pixel(1, 0).0, [64, 64, 64, 255]);
    assert_eq!(image.get_pixel(1, 1).0, [255, 255, 255, 255]);
}

#[test]
fn rejects_broken_files() {
    let mut bytes = build(&two_layers(*b"v011", Some(150), Packing::Rle));
    bytes.truncate(bytes.len() - 40);
    assert!(convert(&bytes, Format::Xcf, Format::Png).is_err());
    assert!(convert(b"gimp xcf v011", Format::Xcf, Format::Png).is_err());
}
