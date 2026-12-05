use std::fmt::{self, Display, Formatter, Write};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use crunch_core::{BoxError, Format};
use std::io::Cursor;

use image::{DynamicImage, ImageFormat, RgbImage};

use crate::bytes::{array, u16_le, u32_le, usize_le};
use crate::config::{MAX_ELEMENTS, TEXT_ADVANCE};
use crate::geometry::{FillRule, Matrix, Path, Point};
use crate::number::{Num, count_to_f64, unit_to_byte};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub color: Rgb,
    pub width: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Style {
    pub fill: Option<Rgb>,
    pub rule: FillRule,
    pub stroke: Option<Stroke>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    #[default]
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, Debug)]
pub struct Text<'a> {
    pub content: &'a str,
    pub placement: Matrix,
    pub size: f64,
    pub color: Rgb,
    pub font: Option<&'a str>,
    pub anchor: Anchor,
    pub bold: bool,
    pub italic: bool,
}

pub struct Canvas {
    body: String,
    bounds: Rect,
    elements: usize,
}

impl Rect {
    pub const EMPTY: Self = Self {
        left: f64::INFINITY,
        top: f64::INFINITY,
        right: f64::NEG_INFINITY,
        bottom: f64::NEG_INFINITY,
    };

    pub fn spanning(first: Point, second: Point) -> Self {
        Self::EMPTY.include(first).include(second)
    }

    pub fn include(self, point: Point) -> Self {
        if !point.x.is_finite() || !point.y.is_finite() {
            return self;
        }
        Self {
            left: self.left.min(point.x),
            top: self.top.min(point.y),
            right: self.right.max(point.x),
            bottom: self.bottom.max(point.y),
        }
    }

    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }

    pub fn is_valid(&self) -> bool {
        self.left <= self.right && self.top <= self.bottom
    }

    pub fn has_area(&self) -> bool {
        self.is_valid() && self.width() > 0.0 && self.height() > 0.0
    }

    pub fn grow(self, margin: f64) -> Self {
        Self {
            left: self.left - margin,
            top: self.top - margin,
            right: self.right + margin,
            bottom: self.bottom + margin,
        }
    }

    pub fn transform(self, matrix: Matrix) -> Self {
        [
            Point::new(self.left, self.top),
            Point::new(self.right, self.top),
            Point::new(self.right, self.bottom),
            Point::new(self.left, self.bottom),
        ]
        .into_iter()
        .map(|point| matrix.apply(point))
        .fold(Self::EMPTY, Self::include)
    }
}

impl Style {
    pub const fn filled(color: Rgb) -> Self {
        Self {
            fill: Some(color),
            rule: FillRule::NonZero,
            stroke: None,
        }
    }

    pub const fn stroked(color: Rgb, width: f64) -> Self {
        Self {
            fill: None,
            rule: FillRule::NonZero,
            stroke: Some(Stroke { color, width }),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.fill.is_some() || self.stroke.is_some()
    }
}

pub fn font_style(name: &str) -> (String, bool, bool) {
    let (base, style) = name.split_once('-').unwrap_or((name, ""));
    let family = match base {
        "Times" => "Times New Roman",
        "Helvetica" | "ArialMT" | "Arial" => "Arial",
        "Courier" => "Courier New",
        other => other,
    };
    (
        family.to_owned(),
        style.contains("Bold") || style.contains("Black") || style.contains("Heavy"),
        style.contains("Italic") || style.contains("Oblique"),
    )
}

fn escape(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_control() || *character == '\t')
        .fold(String::new(), |mut out, character| {
            match character {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                other => out.push(other),
            }
            out
        })
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

impl Canvas {
    pub fn new() -> Self {
        Self {
            body: String::new(),
            bounds: Rect::EMPTY,
            elements: 0,
        }
    }

    fn count(&mut self) -> Result<(), BoxError> {
        self.elements += 1;
        if self.elements > MAX_ELEMENTS {
            return Err("the drawing has too many shapes".into());
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.elements == 0
    }

    pub fn draw(&mut self, path: &Path, style: &Style) -> Result<(), BoxError> {
        if path.is_empty() || !style.is_visible() {
            return Ok(());
        }
        self.count()?;
        let margin = style.stroke.map_or(0.0, |stroke| stroke.width / 2.0);
        self.bounds = path
            .points()
            .fold(Rect::EMPTY, Rect::include)
            .grow(margin)
            .corners()
            .fold(self.bounds, Rect::include);
        self.body.push_str("<path d=\"");
        path.write_data(&mut self.body)?;
        self.body.push('"');
        self.write_style(style)?;
        self.body.push_str("/>");
        Ok(())
    }

    fn write_style(&mut self, style: &Style) -> Result<(), BoxError> {
        match style.fill {
            Some(color) => write!(self.body, " fill=\"{color}\"")?,
            None => self.body.push_str(" fill=\"none\""),
        }
        if style.fill.is_some() && style.rule == FillRule::EvenOdd {
            self.body.push_str(" fill-rule=\"evenodd\"");
        }
        if let Some(stroke) = style.stroke {
            write!(
                self.body,
                " stroke=\"{}\" stroke-width=\"{}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"",
                stroke.color,
                Num(stroke.width)
            )?;
        }
        Ok(())
    }

    pub fn text(&mut self, text: &Text<'_>) -> Result<(), BoxError> {
        let content = escape(text.content);
        if content.trim().is_empty() || text.size <= 0.0 {
            return Ok(());
        }
        self.count()?;
        let advance = text.size * TEXT_ADVANCE * count_to_f64(text.content.chars().count());
        let shift = match text.anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => advance / 2.0,
            Anchor::End => advance,
        };
        self.bounds = Rect::spanning(
            Point::new(-shift, -text.size),
            Point::new(advance - shift, text.size / 4.0),
        )
        .transform(text.placement)
        .corners()
        .fold(self.bounds, Rect::include);
        write!(
            self.body,
            "<text transform=\"{}\" font-size=\"{}\" fill=\"{}\" xml:space=\"preserve\"",
            text.placement,
            Num(text.size),
            text.color
        )?;
        if let Some(font) = text.font.filter(|font| !font.trim().is_empty()) {
            write!(self.body, " font-family=\"{}\"", escape(font))?;
        }
        self.body.push_str(match text.anchor {
            Anchor::Start => "",
            Anchor::Middle => " text-anchor=\"middle\"",
            Anchor::End => " text-anchor=\"end\"",
        });
        if text.bold {
            self.body.push_str(" font-weight=\"bold\"");
        }
        if text.italic {
            self.body.push_str(" font-style=\"italic\"");
        }
        write!(self.body, ">{content}</text>")?;
        Ok(())
    }

    pub fn image(&mut self, href: &str, placement: Matrix, size: Point) -> Result<(), BoxError> {
        self.count()?;
        self.bounds = Rect::spanning(Point::default(), size)
            .transform(placement)
            .corners()
            .fold(self.bounds, Rect::include);
        write!(
            self.body,
            "<image width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" transform=\"{placement}\" xlink:href=\"{href}\"/>",
            Num(size.x),
            Num(size.y)
        )?;
        Ok(())
    }

    pub fn finish(self, view: Option<Rect>) -> Result<Vec<u8>, BoxError> {
        let frame = view
            .filter(Rect::has_area)
            .or_else(|| self.bounds.is_valid().then_some(self.bounds))
            .ok_or("the drawing is empty")?;
        let frame = if frame.has_area() {
            frame
        } else {
            frame.grow(1.0)
        };
        let mut svg = String::with_capacity(self.body.len() + 256);
        write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\">",
            Num(frame.left),
            Num(frame.top),
            Num(frame.width()),
            Num(frame.height()),
            Num(frame.width()),
            Num(frame.height())
        )?;
        svg.push_str(&self.body);
        svg.push_str("</svg>");
        Ok(svg.into_bytes())
    }
}

impl Rect {
    fn corners(self) -> impl Iterator<Item = Point> {
        let points = if self.is_valid() {
            vec![
                Point::new(self.left, self.top),
                Point::new(self.right, self.bottom),
            ]
        } else {
            Vec::new()
        };
        points.into_iter()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Rgb {
    pub const BLACK: Self = Self::new(0, 0, 0);
    pub const WHITE: Self = Self::new(255, 255, 255);

    pub const fn new(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    pub fn from_unit(red: f64, green: f64, blue: f64) -> Self {
        Self::new(unit_to_byte(red), unit_to_byte(green), unit_to_byte(blue))
    }

    pub fn gray(level: f64) -> Self {
        Self::from_unit(level, level, level)
    }

    pub fn cmyk(cyan: f64, magenta: f64, yellow: f64, black: f64) -> Self {
        let channel = |value: f64| (1.0 - value.clamp(0.0, 1.0)) * (1.0 - black.clamp(0.0, 1.0));
        Self::from_unit(channel(cyan), channel(magenta), channel(yellow))
    }

    pub fn colorref(value: u32) -> Self {
        let [red, green, blue, _] = value.to_le_bytes();
        Self::new(red, green, blue)
    }

    pub fn hex(text: &str) -> Option<Self> {
        let digits = text.trim().trim_start_matches('#');
        let value = u32::from_str_radix(digits, 16).ok()?;
        let [blue, green, red, _] = value.to_le_bytes();
        matches!(digits.len(), 6 | 8).then_some(Self::new(red, green, blue))
    }
}

impl Display for Rgb {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "#{:02x}{:02x}{:02x}",
            self.red, self.green, self.blue
        )
    }
}

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const BMP_FILE_HEADER: usize = 14;
const CORE_HEADER: usize = 12;
const INFO_HEADER: usize = 40;
const BI_BITFIELDS: u32 = 3;

pub struct Picture {
    pub href: String,
    pub size: Point,
}

pub fn dib_to_bmp(dib: &[u8]) -> Result<Vec<u8>, BoxError> {
    let header = usize_le(dib, 0)?;
    let core = header == CORE_HEADER;
    let bits = if core {
        u16_le(dib, 10)?
    } else {
        u16_le(dib, 14)?
    };
    let used = if core || header < INFO_HEADER {
        0
    } else {
        usize_le(dib, 32)?
    };
    let entries = match (used, bits) {
        (0, 1 | 2 | 4 | 8) => 1usize << bits,
        (count, _) => count,
    };
    let masks = if !core && header == INFO_HEADER && u32_le(dib, 16)? == BI_BITFIELDS {
        12
    } else {
        0
    };
    let palette = entries
        .checked_mul(if core { 3 } else { 4 })
        .ok_or("the bitmap palette is too large")?;
    let offset = BMP_FILE_HEADER + header + masks + palette;
    let total = u32::try_from(BMP_FILE_HEADER + dib.len())?;
    let mut bmp = Vec::with_capacity(BMP_FILE_HEADER + dib.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&total.to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&u32::try_from(offset)?.to_le_bytes());
    bmp.extend_from_slice(dib);
    Ok(bmp)
}

pub fn picture(bytes: &[u8], format: Format) -> Result<Picture, BoxError> {
    let png = if format == Format::Png && bytes.starts_with(PNG_SIGNATURE) {
        bytes.to_vec()
    } else {
        png(&image::load_from_memory_with_format(
            bytes,
            ImageFormat::from_extension(format.extension())
                .ok_or("the embedded image format is unknown")?,
        )?)?
    };
    let width = u32::from_be_bytes(array(&png, 16)?);
    let height = u32::from_be_bytes(array(&png, 20)?);
    Ok(Picture {
        href: format!("data:image/png;base64,{}", STANDARD.encode(&png)),
        size: Point::new(f64::from(width), f64::from(height)),
    })
}

pub fn png(image: &DynamicImage) -> Result<Vec<u8>, BoxError> {
    let mut output = Cursor::new(Vec::new());
    image.write_to(&mut output, ImageFormat::Png)?;
    Ok(output.into_inner())
}

pub fn image_format(name: &str) -> Option<Format> {
    let (_, extension) = name.rsplit_once('.')?;
    [
        ("png", Format::Png),
        ("jpg", Format::Jpeg),
        ("jpeg", Format::Jpeg),
        ("gif", Format::Gif),
        ("bmp", Format::Bmp),
        ("tif", Format::Tiff),
        ("tiff", Format::Tiff),
    ]
    .into_iter()
    .find_map(|(known, format)| extension.eq_ignore_ascii_case(known).then_some(format))
}

pub fn rgb_picture(width: u32, height: u32, pixels: Vec<u8>) -> Result<Picture, BoxError> {
    let image = RgbImage::from_raw(width, height, pixels)
        .ok_or("the pixel data does not match the image size")?;
    picture(&png(&DynamicImage::ImageRgb8(image))?, Format::Png)
}

pub fn dib_picture(dib: &[u8]) -> Result<Picture, BoxError> {
    picture(&dib_to_bmp(dib)?, Format::Bmp)
}

pub fn thumbnail(bytes: &[u8], format: Format) -> Result<Vec<u8>, BoxError> {
    let picture = picture(bytes, format)?;
    let mut canvas = Canvas::new();
    canvas.image(&picture.href, Matrix::IDENTITY, picture.size)?;
    canvas.finish(None)
}
