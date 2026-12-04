use std::io::Read;
use std::str::from_utf8;

use crunch_core::BoxError;
use flate2::read::ZlibDecoder;
use image::{DynamicImage, RgbaImage};

use super::config::{MAX_PIXELS, MAX_XCF_LAYERS, MAX_XCF_PROPERTIES};

const MAGIC: &[u8] = b"gimp xcf ";
const TILE: usize = 64;
const FULL: u16 = u16::MAX;
const WIDE_POINTER_VERSION: u32 = 11;
const PRECISION_VERSION: u32 = 4;
const EFFECTS_VERSION: u32 = 20;
const PROP_END: u32 = 0;
const PROP_COLORMAP: u32 = 1;
const PROP_OPACITY: u32 = 6;
const PROP_VISIBLE: u32 = 8;
const PROP_APPLY_MASK: u32 = 11;
const PROP_OFFSETS: u32 = 15;
const PROP_COMPRESSION: u32 = 17;
const PROP_GROUP_ITEM: u32 = 29;
const PROP_ITEM_PATH: u32 = 30;
const PROP_FLOAT_OPACITY: u32 = 33;
const SRGB_LINEAR_LIMIT: f32 = 0.040_448_237;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Base {
    Rgb,
    Gray,
    Indexed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Compression {
    None,
    Rle,
    Zlib,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Component {
    U8,
    U16,
    U32,
    F16,
    F32,
    F64,
}

impl Component {
    fn bytes(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::U16 | Self::F16 => 2,
            Self::U32 | Self::F32 => 4,
            Self::F64 => 8,
        }
    }

    fn level(self, bytes: &[u8]) -> u16 {
        let word = |count: usize| {
            bytes
                .iter()
                .take(count)
                .fold(0u64, |acc, byte| (acc << 8) | u64::from(*byte))
        };
        match self {
            Self::U8 => u16::from(bytes.first().copied().unwrap_or_default()) * 257,
            Self::U16 => u16::try_from(word(2)).unwrap_or_default(),
            Self::U32 => u16::try_from(word(4) >> 16).unwrap_or_default(),
            Self::F16 => unit(word(2), 10, 5),
            Self::F32 => unit(word(4), 23, 8),
            Self::F64 => unit(word(8), 52, 11),
        }
    }
}

fn unit(bits: u64, mantissa_bits: u32, exponent_bits: u32) -> u16 {
    let sign = bits >> (mantissa_bits + exponent_bits);
    let exponent = (bits >> mantissa_bits) & ((1 << exponent_bits) - 1);
    let offset = (1u64 << (exponent_bits - 1)) - 1;
    if sign != 0 || exponent == 0 {
        return 0;
    }
    if exponent >= offset {
        return FULL;
    }
    let mantissa = u128::from((bits & ((1 << mantissa_bits) - 1)) | (1 << mantissa_bits));
    let shift = u32::try_from(offset - exponent)
        .unwrap_or(u32::MAX)
        .saturating_add(mantissa_bits);
    if shift >= 127 {
        return 0;
    }
    let scaled = (mantissa * u128::from(FULL) + (1u128 << (shift - 1))) >> shift;
    u16::try_from(scaled).unwrap_or(FULL)
}

#[derive(Clone, Copy)]
struct Precision {
    component: Component,
    linear: bool,
}

impl Precision {
    fn parse(version: u32, code: u32) -> Result<Self, BoxError> {
        let (component, linear) = match (version, code) {
            (4, 0) => (Component::U8, false),
            (4, 1) => (Component::U16, false),
            (4, 2) => (Component::U32, true),
            (4, 3) => (Component::F16, true),
            (4, 4) => (Component::F32, true),
            (5 | 6, 400 | 450) | (7.., 500 | 550) => (Component::F16, code.is_multiple_of(100)),
            (5 | 6, 500 | 550) | (7.., 600 | 650) => (Component::F32, code.is_multiple_of(100)),
            (7.., 700 | 750) => (Component::F64, code == 700),
            (5.., 100 | 150) => (Component::U8, code == 100),
            (5.., 200 | 250) => (Component::U16, code == 200),
            (5.., 300 | 350) => (Component::U32, code == 300),
            _ => return Err("the xcf precision is not supported".into()),
        };
        Ok(Self { component, linear })
    }
}

struct Reader<'a> {
    data: &'a [u8],
    position: usize,
    wide: bool,
}

impl<'a> Reader<'a> {
    fn at(&self, position: usize) -> Self {
        Self {
            data: self.data,
            position,
            wide: self.wide,
        }
    }

    fn bytes(&mut self, count: usize) -> Result<&'a [u8], BoxError> {
        let end = self
            .position
            .checked_add(count)
            .ok_or("the xcf file is truncated")?;
        let bytes = self
            .data
            .get(self.position..end)
            .ok_or("the xcf file is truncated")?;
        self.position = end;
        Ok(bytes)
    }

    fn word(&mut self) -> Result<u32, BoxError> {
        let bytes = self.bytes(4)?.try_into()?;
        Ok(u32::from_be_bytes(bytes))
    }

    fn size(&mut self) -> Result<usize, BoxError> {
        Ok(usize::try_from(self.word()?)?)
    }

    fn pointer(&mut self) -> Result<usize, BoxError> {
        if self.wide {
            let bytes = self.bytes(8)?.try_into()?;
            Ok(usize::try_from(u64::from_be_bytes(bytes))?)
        } else {
            self.size()
        }
    }

    fn skip_string(&mut self) -> Result<(), BoxError> {
        let length = self.size()?;
        self.bytes(length).map(|_| ())
    }
}

struct Header {
    version: u32,
    width: usize,
    height: usize,
    base: Base,
    precision: Precision,
    compression: Compression,
    colormap: Vec<[u8; 3]>,
}

#[derive(Default)]
struct LayerProperties {
    opacity: Option<u16>,
    visible: Option<bool>,
    apply_mask: Option<bool>,
    offset: (i64, i64),
    group: bool,
    depth: usize,
}

struct Layer {
    width: usize,
    height: usize,
    alpha: bool,
    properties: LayerProperties,
    hierarchy: usize,
    mask: usize,
}

pub fn gimp(input: &[u8]) -> Result<DynamicImage, BoxError> {
    let mut reader = Reader {
        data: input,
        position: 0,
        wide: false,
    };
    let header = header(&mut reader)?;
    let mut layers = Vec::new();
    loop {
        let pointer = reader.pointer()?;
        if pointer == 0 {
            break;
        }
        if layers.len() >= MAX_XCF_LAYERS {
            return Err("the xcf file has too many layers".into());
        }
        layers.push(layer(&mut reader.at(pointer), header.version)?);
    }
    let canvas = composite(&reader, &header, &layers)?;
    let pixels = canvas.iter().flat_map(|pixel| pixel.map(narrow)).collect();
    let image = RgbaImage::from_raw(
        u32::try_from(header.width)?,
        u32::try_from(header.height)?,
        pixels,
    )
    .ok_or("the xcf canvas does not match its size")?;
    Ok(image.into())
}

fn fits(width: usize, height: usize) -> bool {
    width
        .checked_mul(height)
        .is_some_and(|area| area <= MAX_PIXELS)
}

fn narrow(level: u16) -> u8 {
    u8::try_from((u32::from(level) * 255 + u32::from(FULL / 2)) / u32::from(FULL))
        .unwrap_or(u8::MAX)
}

fn header(reader: &mut Reader) -> Result<Header, BoxError> {
    let tag = reader.bytes(14)?;
    if !tag.starts_with(MAGIC) || tag.last() != Some(&0) {
        return Err("the file is not a gimp xcf image".into());
    }
    let version = match tag.get(9..13) {
        Some(b"file") => 0,
        Some([b'v', digits @ ..]) => from_utf8(digits)?.parse()?,
        _ => return Err("the xcf version is unknown".into()),
    };
    reader.wide = version >= WIDE_POINTER_VERSION;
    let (width, height) = (reader.size()?, reader.size()?);
    if width == 0 || height == 0 || !fits(width, height) {
        return Err("the xcf canvas size is out of range".into());
    }
    let base = match reader.word()? {
        0 => Base::Rgb,
        1 => Base::Gray,
        2 => Base::Indexed,
        _ => return Err("the xcf color mode is unknown".into()),
    };
    let precision = if version >= PRECISION_VERSION {
        Precision::parse(version, reader.word()?)?
    } else {
        Precision {
            component: Component::U8,
            linear: false,
        }
    };
    let mut header = Header {
        version,
        width,
        height,
        base,
        precision,
        compression: Compression::None,
        colormap: Vec::new(),
    };
    image_properties(reader, &mut header)?;
    Ok(header)
}

fn image_properties(reader: &mut Reader, header: &mut Header) -> Result<(), BoxError> {
    for _ in 0..MAX_XCF_PROPERTIES {
        let (kind, length) = (reader.word()?, reader.size()?);
        match kind {
            PROP_END => return Ok(()),
            PROP_COLORMAP => {
                let count = reader.size()?;
                header.colormap = if header.version == 0 {
                    reader.bytes(count)?;
                    (0..count)
                        .map(|index| [u8::try_from(index).unwrap_or(u8::MAX); 3])
                        .collect()
                } else {
                    reader
                        .bytes(
                            count
                                .checked_mul(3)
                                .ok_or("the xcf colormap is too large")?,
                        )?
                        .as_chunks::<3>()
                        .0
                        .to_vec()
                };
            }
            PROP_COMPRESSION => {
                let payload = reader.bytes(length)?;
                header.compression = match payload.first() {
                    Some(0) => Compression::None,
                    Some(1) => Compression::Rle,
                    Some(2) => Compression::Zlib,
                    _ => return Err("the xcf compression is not supported".into()),
                };
            }
            _ => {
                reader.bytes(length)?;
            }
        }
    }
    Err("the xcf image has too many properties".into())
}

fn layer(reader: &mut Reader, version: u32) -> Result<Layer, BoxError> {
    let (width, height, kind) = (reader.size()?, reader.size()?, reader.word()?);
    if !fits(width, height) {
        return Err("the xcf layer is too large".into());
    }
    reader.skip_string()?;
    let properties = layer_properties(reader)?;
    let hierarchy = reader.pointer()?;
    let mask = reader.pointer()?;
    if version >= EFFECTS_VERSION {
        reader.pointer()?;
    }
    Ok(Layer {
        width,
        height,
        alpha: kind % 2 == 1,
        properties,
        hierarchy,
        mask,
    })
}

fn layer_properties(reader: &mut Reader) -> Result<LayerProperties, BoxError> {
    let mut properties = LayerProperties {
        depth: 1,
        ..LayerProperties::default()
    };
    for _ in 0..MAX_XCF_PROPERTIES {
        let (kind, length) = (reader.word()?, reader.size()?);
        let payload = reader.bytes(length)?;
        let mut fields = payload
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| u32::from_be_bytes(*bytes));
        let mut field = || fields.next().ok_or("the xcf layer property is truncated");
        match kind {
            PROP_END => return Ok(properties),
            PROP_OPACITY => properties.opacity = Some(u16::try_from(field()?.min(255))? * 257),
            PROP_FLOAT_OPACITY => properties.opacity = Some(unit(u64::from(field()?), 23, 8)),
            PROP_VISIBLE => properties.visible = Some(field()? != 0),
            PROP_APPLY_MASK => properties.apply_mask = Some(field()? != 0),
            PROP_OFFSETS => {
                let (x, y) = (field()?, field()?);
                properties.offset = (i64::from(x.cast_signed()), i64::from(y.cast_signed()));
            }
            PROP_GROUP_ITEM => properties.group = true,
            PROP_ITEM_PATH => properties.depth = (length / 4).max(1),
            _ => {}
        }
    }
    Err("the xcf layer has too many properties".into())
}

struct Effective {
    visible: bool,
    opacity: u16,
}

fn effective(layers: &[Layer]) -> Vec<Effective> {
    let mut ancestors: Vec<Effective> = Vec::new();
    layers
        .iter()
        .map(|layer| {
            ancestors.truncate(layer.properties.depth - 1);
            let visible = layer.properties.visible.unwrap_or(true)
                && ancestors.iter().all(|parent| parent.visible);
            let own = layer.properties.opacity.unwrap_or(FULL);
            let opacity = ancestors
                .iter()
                .fold(own, |opacity, parent| scale(opacity, parent.opacity));
            if layer.properties.group {
                ancestors.push(Effective { visible, opacity });
            }
            Effective { visible, opacity }
        })
        .collect()
}

fn scale(value: u16, factor: u16) -> u16 {
    u16::try_from(u32::from(value) * u32::from(factor) / u32::from(FULL)).unwrap_or(FULL)
}

fn composite(
    reader: &Reader,
    header: &Header,
    layers: &[Layer],
) -> Result<Vec<[u16; 4]>, BoxError> {
    let mut canvas = vec![[0u16; 4]; header.width * header.height];
    let states = effective(layers);
    for (layer, state) in layers.iter().zip(&states).rev() {
        if !state.visible || layer.properties.group || state.opacity == 0 {
            continue;
        }
        let pixels = drawable(
            reader,
            header,
            layer.hierarchy,
            layer.width,
            layer.height,
            Channels::Color(layer.alpha),
        )?;
        let mask = if layer.mask != 0 && layer.properties.apply_mask.unwrap_or(true) {
            Some(mask(reader, header, layer)?)
        } else {
            None
        };
        for (index, pixel) in pixels.iter().enumerate() {
            let (x, y) = (index % layer.width, index / layer.width);
            let (Ok(x), Ok(y)) = (i64::try_from(x), i64::try_from(y)) else {
                continue;
            };
            let (Ok(cx), Ok(cy)) = (
                usize::try_from(x + layer.properties.offset.0),
                usize::try_from(y + layer.properties.offset.1),
            ) else {
                continue;
            };
            if cx >= header.width || cy >= header.height {
                continue;
            }
            let coverage = mask
                .as_ref()
                .and_then(|mask| mask.get(index))
                .map_or(FULL, |level| level[0]);
            if let Some(target) = canvas.get_mut(cy * header.width + cx) {
                *target = over(*pixel, *target, scale(state.opacity, coverage));
            }
        }
    }
    Ok(canvas)
}

fn mask(reader: &Reader, header: &Header, layer: &Layer) -> Result<Vec<[u16; 4]>, BoxError> {
    let mut channel = reader.at(layer.mask);
    let (width, height) = (channel.size()?, channel.size()?);
    if width != layer.width || height != layer.height {
        return Err("the xcf layer mask does not match its layer".into());
    }
    channel.skip_string()?;
    layer_properties(&mut channel)?;
    let hierarchy = channel.pointer()?;
    drawable(reader, header, hierarchy, width, height, Channels::Mask)
}

fn over(source: [u16; 4], target: [u16; 4], opacity: u16) -> [u16; 4] {
    let full = u64::from(FULL);
    let alpha = u64::from(source[3]) * u64::from(opacity) / full;
    let below = u64::from(target[3]) * (full - alpha) / full;
    let total = alpha + below;
    if total == 0 {
        return [0; 4];
    }
    let mix = |index: usize| {
        let value = (u64::from(source[index]) * alpha + u64::from(target[index]) * below) / total;
        u16::try_from(value).unwrap_or(FULL)
    };
    [mix(0), mix(1), mix(2), u16::try_from(total).unwrap_or(FULL)]
}

#[derive(Clone, Copy)]
enum Channels {
    Color(bool),
    Mask,
}

fn drawable(
    reader: &Reader,
    header: &Header,
    hierarchy: usize,
    width: usize,
    height: usize,
    channels: Channels,
) -> Result<Vec<[u16; 4]>, BoxError> {
    let count = match (channels, header.base) {
        (Channels::Mask, _) => 1,
        (Channels::Color(alpha), Base::Rgb) => 3 + usize::from(alpha),
        (Channels::Color(alpha), Base::Gray | Base::Indexed) => 1 + usize::from(alpha),
    };
    let component = if header.base == Base::Indexed && matches!(channels, Channels::Color(_)) {
        Component::U8
    } else {
        header.precision.component
    };
    let bpp = count * component.bytes();
    let mut level = reader.at(hierarchy);
    let (_, _, stored) = (level.size()?, level.size()?, level.size()?);
    if stored != bpp {
        return Err("the xcf pixel depth does not match the image".into());
    }
    let mut level = reader.at(level.pointer()?);
    let (level_width, level_height) = (level.size()?, level.size()?);
    if level_width != width || level_height != height {
        return Err("the xcf level size does not match its layer".into());
    }
    let raw = tiles(&mut level, header.compression, width, height, bpp)?;
    let palette = Palette {
        colors: &header.colormap,
        curve: (header.precision.linear && header.base != Base::Indexed).then(srgb_curve),
        gray: header.base != Base::Rgb,
        indexed: header.base == Base::Indexed && matches!(channels, Channels::Color(_)),
    };
    Ok(raw
        .chunks_exact(bpp)
        .map(|pixel| palette.convert(pixel, component, count, channels))
        .collect())
}

struct Palette<'a> {
    colors: &'a [[u8; 3]],
    curve: Option<Vec<f32>>,
    gray: bool,
    indexed: bool,
}

impl Palette<'_> {
    fn convert(
        &self,
        pixel: &[u8],
        component: Component,
        count: usize,
        channels: Channels,
    ) -> [u16; 4] {
        let levels: Vec<u16> = pixel
            .chunks_exact(component.bytes())
            .map(|bytes| component.level(bytes))
            .collect();
        let get = |index: usize| levels.get(index).copied().unwrap_or(FULL);
        if let Channels::Mask = channels {
            return [get(0); 4];
        }
        let alpha = if matches!(channels, Channels::Color(true)) {
            get(count - 1)
        } else {
            FULL
        };
        if self.indexed {
            let index = usize::from(pixel.first().copied().unwrap_or_default());
            let color = self.colors.get(index).copied().unwrap_or_default();
            return [
                u16::from(color[0]) * 257,
                u16::from(color[1]) * 257,
                u16::from(color[2]) * 257,
                alpha,
            ];
        }
        let encode = |level: u16| match &self.curve {
            Some(curve) => {
                let linear = f32::from(level) / f32::from(FULL);
                let code = curve.partition_point(|threshold| *threshold <= linear);
                u16::try_from(code).unwrap_or(255) * 257
            }
            None => level,
        };
        if self.gray {
            let gray = encode(get(0));
            return [gray, gray, gray, alpha];
        }
        [encode(get(0)), encode(get(1)), encode(get(2)), alpha]
    }
}

fn srgb_curve() -> Vec<f32> {
    (1..=255u16)
        .map(|code| {
            let encoded = (f32::from(code) - 0.5) / 255.0;
            if encoded <= SRGB_LINEAR_LIMIT {
                encoded / 12.92
            } else {
                ((encoded + 0.055) / 1.055).powf(2.4)
            }
        })
        .collect()
}

fn tiles(
    level: &mut Reader,
    compression: Compression,
    width: usize,
    height: usize,
    bpp: usize,
) -> Result<Vec<u8>, BoxError> {
    let (columns, rows) = (width.div_ceil(TILE), height.div_ceil(TILE));
    let pointers = (0..columns * rows)
        .map(|_| level.pointer())
        .collect::<Result<Vec<_>, _>>()?;
    let mut raw = vec![0u8; width * height * bpp];
    for (index, start) in pointers.iter().enumerate() {
        let (column, row) = (index % columns, index / columns);
        let tile_width = TILE.min(width - column * TILE);
        let tile_height = TILE.min(height - row * TILE);
        let end = pointers
            .get(index + 1)
            .copied()
            .filter(|end| end > start)
            .unwrap_or(level.data.len());
        let data = level
            .data
            .get(*start..end)
            .ok_or("the xcf tile is out of range")?;
        let pixels = tile(data, compression, tile_width * tile_height, bpp)?;
        for (line, chunk) in pixels.chunks_exact(tile_width * bpp).enumerate() {
            let offset = ((row * TILE + line) * width + column * TILE) * bpp;
            raw.get_mut(offset..offset + chunk.len())
                .ok_or("the xcf tile does not fit its layer")?
                .copy_from_slice(chunk);
        }
    }
    Ok(raw)
}

fn tile(
    data: &[u8],
    compression: Compression,
    pixels: usize,
    bpp: usize,
) -> Result<Vec<u8>, BoxError> {
    let size = pixels * bpp;
    match compression {
        Compression::None => Ok(data
            .get(..size)
            .ok_or("the xcf tile is truncated")?
            .to_vec()),
        Compression::Zlib => {
            let mut output = Vec::with_capacity(size);
            ZlibDecoder::new(data)
                .take(u64::try_from(size)?)
                .read_to_end(&mut output)?;
            if output.len() == size {
                Ok(output)
            } else {
                Err("the xcf tile is truncated".into())
            }
        }
        Compression::Rle => run_length(data, pixels, bpp),
    }
}

fn run_length(data: &[u8], pixels: usize, bpp: usize) -> Result<Vec<u8>, BoxError> {
    let mut output = vec![0u8; pixels * bpp];
    let mut input = data.iter().copied();
    let mut next = || input.next().ok_or("the xcf tile is truncated");
    for plane in 0..bpp {
        let mut filled = 0;
        while filled < pixels {
            let opcode = next()?;
            let (length, literal) = match opcode {
                0..=126 => (usize::from(opcode) + 1, false),
                127 => (usize::from(u16::from_be_bytes([next()?, next()?])), false),
                128 => (usize::from(u16::from_be_bytes([next()?, next()?])), true),
                _ => (256 - usize::from(opcode), true),
            };
            if filled + length > pixels {
                return Err("the xcf tile run overflows".into());
            }
            let value = if literal { 0 } else { next()? };
            for offset in filled..filled + length {
                let byte = if literal { next()? } else { value };
                if let Some(slot) = output.get_mut(offset * bpp + plane) {
                    *slot = byte;
                }
            }
            filled += length;
        }
    }
    Ok(output)
}
