use std::collections::HashMap;
use std::f64::consts::{PI, TAU};
use std::io::Read;

use crunch_core::{BoxError, Format};
use flate2::read::ZlibDecoder;

use super::preview::dib_thumbnail;
use crate::bytes::{f64_le, i16_le, i32_le, slice, u16_le, u32_le, usize_le};
use crate::config::{MAX_ENTRY_SIZE, MAX_NESTING, MAX_RECORDS};
use crate::geometry::{Arc, FillRule, Matrix, Path, Point};
use crate::package::Archive;
use crate::svg::{Canvas, Rect, Rgb, Stroke, Style, thumbnail};

const PIXELS_PER_INCH: f64 = 96.0;
const RIFF_DATA: &str = "content/riffData.cdr";
const ROOT_DATA: &str = "content/root.dat";
const DATA_LIST: &str = "content/dataFileList.dat";
const DATA_FOLDER: &str = "content/data/";
const THUMBNAIL_FOLDER: &str = "metadata/thumbnails/";
const ARGUMENT_GEOMETRY: u32 = 0x1e;
const ARGUMENT_FILL: u32 = 0x14;
const ARGUMENT_OUTLINE: u32 = 0x0a;
const SHAPE_RECTANGLE: u32 = 1;
const SHAPE_ELLIPSE: u32 = 2;
const SHAPE_CURVE: u32 = 3;
const SHAPE_POLYGON: u32 = 0x14;
const SHAPE_PATH: u32 = 0x25;
const MATRIX_TRANSFORM: u16 = 0x08;
const REDIRECTED: [&[u8; 4]; 7] = [
    b"trfd", b"fild", b"outl", b"loda", b"lobj", b"mcfg", b"vrsn",
];
const INLINE_STREAM: u32 = 0xFFFF_FFFF;

#[derive(Default)]
struct Shape {
    path: Path,
    transforms: Vec<Matrix>,
    fill: Option<u32>,
    outline: Option<u32>,
}

struct Cdr<'a> {
    version: u32,
    streams: &'a [Vec<u8>],
    fills: HashMap<u32, Option<Rgb>>,
    outlines: HashMap<u32, Option<Stroke>>,
    pages: Vec<Vec<Shape>>,
    current: Option<Shape>,
    page_size: Point,
    preview: Option<Vec<u8>>,
}

fn inflate(data: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut output = Vec::new();
    ZlibDecoder::new(data)
        .take(MAX_ENTRY_SIZE)
        .read_to_end(&mut output)?;
    Ok(output)
}

fn version_from(character: u8) -> Option<u32> {
    match character {
        b' ' => Some(300),
        b'1'..=b'9' => Some(100 * u32::from(character - b'0')),
        b'A'..=b'Z' => Some(100 * (u32::from(character) - 0x37)),
        _ => None,
    }
}

fn hue_color(hue: f64, saturation: f64, value: f64) -> Rgb {
    let chroma = value * saturation;
    let sector = (hue.rem_euclid(360.0)) / 60.0;
    let secondary = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (red, green, blue) = match sector {
        s if s < 1.0 => (chroma, secondary, 0.0),
        s if s < 2.0 => (secondary, chroma, 0.0),
        s if s < 3.0 => (0.0, chroma, secondary),
        s if s < 4.0 => (0.0, secondary, chroma),
        s if s < 5.0 => (secondary, 0.0, chroma),
        _ => (chroma, 0.0, secondary),
    };
    let offset = value - chroma;
    Rgb::from_unit(red + offset, green + offset, blue + offset)
}

fn lab_color(lightness: f64, green_red: f64, blue_yellow: f64) -> Rgb {
    let middle = (lightness + 16.0) / 116.0;
    let (first, last) = (middle + green_red / 500.0, middle - blue_yellow / 200.0);
    let inverse = |value: f64| {
        if value > 6.0 / 29.0 {
            value * value * value
        } else {
            3.0 * (6.0f64 / 29.0).powi(2) * (value - 4.0 / 29.0)
        }
    };
    let (red, green, blue) = (
        0.9505 * inverse(first),
        inverse(middle),
        1.089 * inverse(last),
    );
    let gamma = |linear: f64| {
        if linear <= 0.003_130_8 {
            12.92 * linear
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        }
    };
    Rgb::from_unit(
        gamma(3.2406 * red - 1.5372 * green - 0.4986 * blue),
        gamma(-0.9689 * red + 1.8758 * green + 0.0415 * blue),
        gamma(0.0557 * red - 0.2040 * green + 1.0570 * blue),
    )
}

fn model_color(model: u16, value: u32) -> Rgb {
    let [c0, c1, c2, c3] = value.to_le_bytes();
    let unit = |byte: u8, scale: f64| f64::from(byte) / scale;
    match model {
        1 | 2 | 0x15 => Rgb::cmyk(
            unit(c0, 100.0),
            unit(c1, 100.0),
            unit(c2, 100.0),
            unit(c3, 100.0),
        ),
        3 | 0x11 => Rgb::cmyk(
            unit(c0, 255.0),
            unit(c1, 255.0),
            unit(c2, 255.0),
            unit(c3, 255.0),
        ),
        4 => Rgb::new(255 - c0, 255 - c1, 255 - c2),
        5 => Rgb::new(c2, c1, c0),
        6 => hue_color(
            f64::from(u16::from_le_bytes([c0, c1])),
            unit(c2, 255.0),
            unit(c3, 255.0),
        ),
        7 => {
            let (lightness, saturation) = (unit(c2, 255.0), unit(c3, 255.0));
            let value = lightness + saturation * lightness.min(1.0 - lightness);
            let saturation = if value > 0.0 {
                2.0 * (1.0 - lightness / value)
            } else {
                0.0
            };
            hue_color(f64::from(u16::from_le_bytes([c0, c1])), saturation, value)
        }
        8 => {
            if c0 == 0 {
                Rgb::WHITE
            } else {
                Rgb::BLACK
            }
        }
        9 => Rgb::new(c0, c0, c0),
        0x0c => lab_color(
            unit(c0, 255.0) * 100.0,
            f64::from(i8::from_le_bytes([c1])),
            f64::from(i8::from_le_bytes([c2])),
        ),
        0x12 => lab_color(
            unit(c0, 255.0) * 100.0,
            f64::from(c1) - 128.0,
            f64::from(c2) - 128.0,
        ),
        0x14 => Rgb::gray(1.0 - unit(c0, 100.0)),
        _ => Rgb::gray(0.5),
    }
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    if !input.starts_with(b"PK") {
        let mut cdr = Cdr::new(&[]);
        return match cdr.render(input) {
            Ok(svg) => Ok(svg),
            Err(error) => cdr.preview.as_deref().map_or(Err(error), dib_thumbnail),
        };
    }
    let mut archive = Archive::open(input)?;
    let (riff, streams) = if archive.contains(RIFF_DATA) {
        (archive.read(RIFF_DATA)?, Vec::new())
    } else {
        let list = archive.read_text(DATA_LIST).unwrap_or_default();
        let streams = list
            .split('\n')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .take(MAX_RECORDS)
            .map(|name| {
                archive
                    .read(&format!("{DATA_FOLDER}{name}"))
                    .unwrap_or_default()
            })
            .collect();
        (archive.read(ROOT_DATA)?, streams)
    };
    let mut cdr = Cdr::new(&streams);
    cdr.render(&riff).or_else(|error| {
        let name = archive
            .names()
            .into_iter()
            .find(|name| name.to_ascii_lowercase().starts_with(THUMBNAIL_FOLDER))
            .ok_or(error)?;
        let format = if name.to_ascii_lowercase().ends_with(".png") {
            Format::Png
        } else {
            Format::Bmp
        };
        thumbnail(&archive.read(&name)?, format)
    })
}

impl<'a> Cdr<'a> {
    fn new(streams: &'a [Vec<u8>]) -> Self {
        Self {
            version: 0,
            streams,
            fills: HashMap::new(),
            outlines: HashMap::new(),
            pages: Vec::new(),
            current: None,
            page_size: Point::default(),
            preview: None,
        }
    }

    fn render(&mut self, riff: &[u8]) -> Result<Vec<u8>, BoxError> {
        if riff.get(0..4) != Some(b"RIFF")
            || !riff
                .get(8..11)
                .is_some_and(|tag| tag.eq_ignore_ascii_case(b"CDR"))
        {
            return Err("this is not a CorelDRAW RIFF document".into());
        }
        self.version = riff
            .get(11)
            .copied()
            .and_then(version_from)
            .ok_or("this CorelDRAW version is not supported")?;
        self.walk(riff, &[], 0)?;
        self.finish_shape();
        self.draw()
    }

    fn wide(&self) -> bool {
        self.version >= 600
    }

    fn coordinate(&self, data: &[u8], offset: usize) -> Result<f64, BoxError> {
        Ok(if self.wide() {
            f64::from(i32_le(data, offset)?) / 254_000.0
        } else {
            f64::from(i16_le(data, offset)?) / 1000.0
        })
    }

    fn coordinate_size(&self) -> usize {
        if self.wide() { 4 } else { 2 }
    }

    fn angle(&self, data: &[u8], offset: usize) -> Result<f64, BoxError> {
        Ok(if self.wide() {
            PI * f64::from(i32_le(data, offset)?) / 180_000_000.0
        } else {
            PI * f64::from(i16_le(data, offset)?) / 1800.0
        })
    }

    fn unsigned(&self, data: &[u8], offset: usize) -> Result<usize, BoxError> {
        if self.wide() {
            usize_le(data, offset)
        } else {
            Ok(usize::from(u16_le(data, offset)?))
        }
    }

    fn walk(&mut self, data: &[u8], blocks: &[u32], depth: usize) -> Result<(), BoxError> {
        if depth > MAX_NESTING {
            return Ok(());
        }
        let mut offset = 0usize;
        for _ in 0..MAX_RECORDS {
            while data.get(offset) == Some(&0) {
                offset += 1;
            }
            let (Some(tag), Ok(stored)) = (data.get(offset..offset + 4), u32_le(data, offset + 4))
            else {
                break;
            };
            let length = usize::try_from(stored)
                .ok()
                .and_then(|index| blocks.get(index))
                .map_or(stored, |length| *length);
            let length = usize::try_from(length)?;
            let start = offset + 8;
            let body = data
                .get(start..start.saturating_add(length).min(data.len()))
                .unwrap_or_default();
            if tag == b"RIFF" || tag == b"LIST" {
                self.list(body, blocks, depth)?;
            } else {
                self.record(tag, body)?;
            }
            offset = start.saturating_add(length);
        }
        Ok(())
    }

    fn list(&mut self, body: &[u8], blocks: &[u32], depth: usize) -> Result<(), BoxError> {
        let kind = body.get(0..4).unwrap_or_default();
        let children = body.get(4..).unwrap_or_default();
        match kind {
            b"cmpr" => {
                let size = usize_le(body, 4)?;
                if body.get(20..24) != Some(b"CPng") {
                    return Err("a compressed CorelDRAW list has an unknown header".into());
                }
                let records = inflate(slice(body, 28, size)?)?;
                let table: Vec<u32> = inflate(body.get(28 + size..).unwrap_or_default())?
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
                    .collect();
                self.walk(&records, &table, depth + 1)
            }
            b"page" => {
                self.finish_shape();
                self.pages.push(Vec::new());
                self.walk(children, blocks, depth + 1)
            }
            b"obj " => {
                self.finish_shape();
                self.current = Some(Shape::default());
                self.walk(children, blocks, depth + 1)?;
                self.finish_shape();
                Ok(())
            }
            b"sytr" => Ok(()),
            _ => {
                if kind
                    .get(0..3)
                    .is_some_and(|tag| tag.eq_ignore_ascii_case(b"CDR"))
                    && let Some(version) = kind.get(3).copied().and_then(version_from)
                {
                    self.version = version;
                }
                self.walk(children, blocks, depth + 1)
            }
        }
    }

    fn finish_shape(&mut self) {
        if let Some(shape) = self.current.take().filter(|shape| !shape.path.is_empty()) {
            if self.pages.is_empty() {
                self.pages.push(Vec::new());
            }
            if let Some(page) = self.pages.last_mut() {
                page.push(shape);
            }
        }
    }

    fn redirect<'b>(&'b self, tag: &[u8], body: &'b [u8]) -> &'b [u8] {
        if self.version < 1600
            || body.len() != 0x10
            || !REDIRECTED.iter().any(|name| name.as_slice() == tag)
        {
            return body;
        }
        let (Ok(stream), Ok(length), Ok(offset)) =
            (u32_le(body, 0), usize_le(body, 4), usize_le(body, 8))
        else {
            return body;
        };
        if stream == INLINE_STREAM {
            return body.get(8..).unwrap_or_default();
        }
        usize::try_from(stream)
            .ok()
            .and_then(|index| self.streams.get(index))
            .and_then(|data| data.get(offset..offset.saturating_add(length).min(data.len())))
            .unwrap_or_default()
    }

    fn record(&mut self, tag: &[u8], body: &[u8]) -> Result<(), BoxError> {
        let body = self.redirect(tag, body).to_vec();
        match tag {
            b"vrsn" => self.version = u32::from(u16_le(&body, 0)?),
            b"mcfg" => self.page_size(&body)?,
            b"DISP" => self.preview = body.get(4..).map(<[u8]>::to_vec),
            b"loda" | b"lobj" => self.arguments(&body)?,
            b"trfd" => self.transforms(&body)?,
            b"fild" | b"fill" => {
                let id = u32_le(&body, 0)?;
                let fill = self.fill(&body).unwrap_or(None);
                self.fills.insert(id, fill);
            }
            b"outl" => {
                let id = u32_le(&body, 0)?;
                let outline = self.outline(&body).unwrap_or(None);
                self.outlines.insert(id, outline);
            }
            _ => {}
        }
        Ok(())
    }

    fn page_size(&mut self, body: &[u8]) -> Result<(), BoxError> {
        let skip = match self.version {
            version if version >= 1300 => 12,
            version if version >= 900 => 4,
            600..=699 => 0x1c,
            _ => 0,
        };
        let size = self.coordinate_size();
        self.page_size = if self.version < 400 {
            let at = skip + 2;
            let (x0, y0) = (
                self.coordinate(body, at)?,
                self.coordinate(body, at + size)?,
            );
            let (x1, y1) = (
                self.coordinate(body, at + 2 * size)?,
                self.coordinate(body, at + 3 * size)?,
            );
            Point::new((x1 - x0).abs(), (y1 - y0).abs())
        } else {
            Point::new(
                self.coordinate(body, skip)?,
                self.coordinate(body, skip + size)?,
            )
        };
        Ok(())
    }

    fn arguments(&mut self, body: &[u8]) -> Result<(), BoxError> {
        let width = self.coordinate_size();
        let count = self.unsigned(body, width)?.min(MAX_RECORDS);
        let (offsets_at, types_at) = (
            self.unsigned(body, 2 * width)?,
            self.unsigned(body, 3 * width)?,
        );
        let chunk = u32::try_from(self.unsigned(body, 4 * width)?)?;
        let chunk = if self.version < 400 && chunk < 6 {
            chunk + 1
        } else {
            chunk
        };
        for index in 0..count {
            let offset = self.unsigned(body, offsets_at + index * width)?;
            let kind = u32::try_from(self.unsigned(body, types_at + (count - 1 - index) * width)?)?;
            let argument = body.get(offset..).unwrap_or_default();
            match kind {
                ARGUMENT_GEOMETRY => {
                    let path = self.geometry(chunk, argument).unwrap_or_default();
                    if let Some(shape) = self.current.as_mut() {
                        shape.path = path;
                    }
                }
                ARGUMENT_FILL | ARGUMENT_OUTLINE if self.version >= 400 => {
                    let id = u32_le(argument, 0)?;
                    if let Some(shape) = self.current.as_mut() {
                        if kind == ARGUMENT_FILL {
                            shape.fill = Some(id);
                        } else {
                            shape.outline = Some(id);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn geometry(&self, chunk: u32, data: &[u8]) -> Result<Path, BoxError> {
        let size = self.coordinate_size();
        match chunk {
            SHAPE_RECTANGLE => {
                let corner = Point::new(self.coordinate(data, 0)?, self.coordinate(data, size)?);
                let radius = if self.version < 900 {
                    self.coordinate(data, 2 * size)?.abs()
                } else {
                    0.0
                };
                let first = Point::new(corner.x.min(0.0), corner.y.min(0.0));
                let second = Point::new(corner.x.max(0.0), corner.y.max(0.0));
                Ok(Path::rounded_rect(
                    first,
                    second,
                    Point::new(radius, radius),
                ))
            }
            SHAPE_ELLIPSE => self.ellipse(data),
            SHAPE_CURVE | SHAPE_POLYGON => {
                let count = usize::from(u16_le(data, 0)?);
                self.points(data, 4, count)
            }
            SHAPE_PATH => {
                let count = usize::from(u16_le(data, 4)?) + usize::from(u16_le(data, 6)?);
                self.points(data, 24, count)
            }
            _ => Ok(Path::new()),
        }
    }

    fn ellipse(&self, data: &[u8]) -> Result<Path, BoxError> {
        let size = self.coordinate_size();
        let (x, y) = (self.coordinate(data, 0)?, self.coordinate(data, size)?);
        let (first, second) = (self.angle(data, 2 * size)?, self.angle(data, 3 * size)?);
        let pie = self.unsigned(data, 4 * size).unwrap_or(0) != 0;
        let center = Point::new(x / 2.0, y / 2.0);
        let radii = Point::new(center.x.abs(), -center.y.abs());
        let (first, second) = (first.rem_euclid(TAU), second.rem_euclid(TAU));
        if (first - second).abs() < f64::EPSILON {
            return Ok(Path::ellipse(center, radii));
        }
        let mut path = Path::new();
        path.arc(Arc {
            center,
            radii,
            start: first,
            sweep: (second - first).rem_euclid(TAU),
        });
        if pie {
            path.line_to(center);
            path.close();
        }
        Ok(path)
    }

    fn points(&self, data: &[u8], start: usize, count: usize) -> Result<Path, BoxError> {
        let size = self.coordinate_size();
        let count = count.min(MAX_RECORDS);
        let points = (0..count)
            .map(|index| {
                let at = start + index * 2 * size;
                Ok(Point::new(
                    self.coordinate(data, at)?,
                    self.coordinate(data, at + size)?,
                ))
            })
            .collect::<Result<Vec<_>, BoxError>>()?;
        let kinds = slice(data, start + count * 2 * size, count)?;
        Ok(trace(&points, kinds))
    }

    fn transforms(&mut self, body: &[u8]) -> Result<(), BoxError> {
        let width = self.coordinate_size();
        let count = self.unsigned(body, width)?.min(MAX_NESTING);
        let offsets_at = self.unsigned(body, 2 * width)?;
        for index in 0..count {
            let mut at = self.unsigned(body, offsets_at + index * width)?;
            if self.version >= 1300 {
                at += 8;
            }
            if u16_le(body, at)? != MATRIX_TRANSFORM {
                continue;
            }
            let matrix = self.matrix(body, at + 2)?;
            if let Some(shape) = self.current.as_mut() {
                shape.transforms.push(matrix);
            }
        }
        Ok(())
    }

    fn matrix(&self, body: &[u8], at: usize) -> Result<Matrix, BoxError> {
        if self.version >= 500 {
            let at = if self.wide() { at + 6 } else { at };
            let divisor = if self.wide() { 254_000.0 } else { 1000.0 };
            let value = |index: usize| f64_le(body, at + index * 8);
            return Ok(Matrix::new(
                value(0)?,
                value(3)?,
                value(1)?,
                value(4)?,
                value(2)? / divisor,
                value(5)? / divisor,
            ));
        }
        let fixed = |offset: usize| -> Result<f64, BoxError> {
            let raw = u32_le(body, offset)?;
            let [low0, low1, high0, high1] = raw.to_le_bytes();
            Ok(f64::from(i16::from_le_bytes([high0, high1]))
                + f64::from(u16::from_le_bytes([low0, low1])) / 65535.0)
        };
        let translation = |offset: usize| -> Result<f64, BoxError> {
            Ok(f64::from(i32_le(body, offset)?) / 1000.0)
        };
        Ok(Matrix::new(
            fixed(at)?,
            fixed(at + 12)?,
            fixed(at + 4)?,
            fixed(at + 16)?,
            translation(at + 8)?,
            translation(at + 20)?,
        ))
    }

    fn color(&self, data: &[u8], at: usize) -> Result<Rgb, BoxError> {
        if self.version >= 500 {
            let mut model = u16_le(data, at)?;
            if model == 1 && self.version >= 1300 {
                model = 0x19;
            }
            let value = if model == 0x1e {
                u32_le(data, at + 2)?
            } else {
                u32_le(data, at + 8)?
            };
            return Ok(model_color(if model == 0x1e { 0x19 } else { model }, value));
        }
        if self.version >= 400 {
            let channel = |index: usize| data.get(at + 2 + index * 2).copied().unwrap_or(0);
            let value = u32::from_le_bytes([channel(0), channel(1), channel(2), channel(3)]);
            return Ok(model_color(u16_le(data, at)?, value));
        }
        Ok(model_color(
            u16::from(data.get(at).copied().unwrap_or(0)),
            u32_le(data, at + 1)?,
        ))
    }

    fn fill(&self, body: &[u8]) -> Result<Option<Rgb>, BoxError> {
        let late = self.version >= 1300;
        let at = if late { 12 } else { 4 };
        match u16_le(body, at)? {
            1 => Ok(Some(self.color(body, at + 2 + if late { 13 } else { 2 })?)),
            2 => {
                let mut cursor = at + 2 + if late { 8 } else { 2 } + 1;
                cursor += match self.version {
                    version if version >= 1300 => 19,
                    600..=1299 => 23,
                    _ => 13,
                };
                cursor += 3 * self.coordinate_size();
                if self.wide() {
                    cursor += 2;
                }
                cursor += self.coordinate_size() + 2 + self.coordinate_size();
                if late {
                    cursor += 3;
                }
                Ok(Some(self.color(body, cursor)?))
            }
            _ => Ok(None),
        }
    }

    fn outline(&self, body: &[u8]) -> Result<Option<Stroke>, BoxError> {
        let mut at = 4usize;
        if self.version >= 1300 {
            for _ in 0..MAX_NESTING {
                let (id, length) = (u32_le(body, at)?, usize_le(body, at + 4)?);
                at += 8;
                if id == 1 {
                    break;
                }
                at = at.saturating_add(length);
            }
        }
        let kind = u16_le(body, at)?;
        at += 6;
        if (600..1300).contains(&self.version) {
            at += 2;
        }
        let width = self.coordinate(body, at)?;
        at += self.coordinate_size();
        let stretch = f64::from(u16_le(body, at)?) / 100.0;
        at += 2 + if self.wide() { 2 } else { 0 } + self.coordinate_size();
        at += match self.version {
            version if version >= 1300 => 46,
            600..=1299 => 52,
            _ => 0,
        };
        let color = self.color(body, at)?;
        let stretch = if stretch > 0.0 { stretch } else { 1.0 };
        Ok((kind & 1 == 0).then_some(Stroke {
            color,
            width: width.abs() * stretch,
        }))
    }

    fn draw(&self) -> Result<Vec<u8>, BoxError> {
        let page = self
            .pages
            .iter()
            .find(|page| !page.is_empty())
            .ok_or("the CorelDRAW document has no shapes")?;
        let (width, height) = (self.page_size.x, self.page_size.y);
        let device = Matrix::new(
            PIXELS_PER_INCH,
            0.0,
            0.0,
            -PIXELS_PER_INCH,
            PIXELS_PER_INCH * width / 2.0,
            PIXELS_PER_INCH * height / 2.0,
        );
        let mut canvas = Canvas::new();
        for shape in page.iter().rev() {
            let placement = shape
                .transforms
                .iter()
                .fold(Matrix::IDENTITY, |matrix, step| matrix.then(*step))
                .then(device);
            let style = Style {
                fill: shape
                    .fill
                    .and_then(|id| self.fills.get(&id).copied().flatten()),
                rule: FillRule::EvenOdd,
                stroke: shape
                    .outline
                    .and_then(|id| self.outlines.get(&id).copied().flatten())
                    .map(|stroke| Stroke {
                        width: (stroke.width * PIXELS_PER_INCH).max(0.5),
                        ..stroke
                    }),
            };
            canvas.draw(&shape.path.transform(placement), &style)?;
        }
        let frame = (width > 0.0 && height > 0.0).then(|| {
            Rect::spanning(
                Point::default(),
                Point::new(width * PIXELS_PER_INCH, height * PIXELS_PER_INCH),
            )
        });
        canvas.finish(frame)
    }
}

fn trace(points: &[Point], kinds: &[u8]) -> Path {
    let mut path = Path::new();
    let mut controls: Vec<Point> = Vec::new();
    for (point, kind) in points.iter().zip(kinds) {
        let closing = kind & 0x08 != 0;
        match kind & 0xC0 {
            0x00 => {
                if closing {
                    path.close();
                }
                path.move_to(*point);
                controls.clear();
                continue;
            }
            0x40 => path.extend_to(*point),
            0x80 => {
                match controls.as_slice() {
                    [first, second] => path.cubic_to(*first, *second, *point),
                    _ => path.extend_to(*point),
                }
                controls.clear();
            }
            _ => {
                controls.push(*point);
                continue;
            }
        }
        if closing {
            path.close();
        }
    }
    path
}
