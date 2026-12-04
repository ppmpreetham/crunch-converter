use std::f64::consts::TAU;

use crunch_core::BoxError;

use crate::config::MAX_RECORDS;
use crate::geometry::{Arc, FillRule, Matrix, Path, Point};
use crate::svg::{Anchor, Canvas, Rect, Rgb, Stroke, Style, Text};

const LONG_FORM: u16 = 31;
const PARTITION_FLAG: u16 = 0x8000;
const NOMINAL_WIDTH: f64 = 1.0 / 1000.0;
const DEFAULT_TEXT: f64 = 1.0 / 100.0;
const DEFAULT_EXTENT: f64 = 32767.0;
const DEFAULT_PALETTE: [Rgb; 8] = [
    Rgb::WHITE,
    Rgb::BLACK,
    Rgb::new(255, 0, 0),
    Rgb::new(0, 255, 0),
    Rgb::new(0, 0, 255),
    Rgb::new(255, 255, 0),
    Rgb::new(0, 255, 255),
    Rgb::new(255, 0, 255),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Real {
    Fixed32,
    Fixed64,
    Float32,
    Float64,
}

#[derive(Clone, Copy)]
struct Precision {
    integer: usize,
    real: Real,
    index: usize,
    color: usize,
    color_index: usize,
    vdc_real: bool,
    vdc_integer: usize,
    vdc_float: Real,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Interior {
    Hollow,
    Solid,
    Empty,
}

struct Attributes {
    line_color: Rgb,
    line_width: f64,
    fill_color: Rgb,
    interior: Interior,
    edge_color: Rgb,
    edge_width: f64,
    edge_visible: bool,
    text_color: Rgb,
    text_height: Option<f64>,
    text_angle: f64,
}

struct Cgm {
    precision: Precision,
    direct: bool,
    scaled_line: bool,
    scaled_edge: bool,
    extent: (Point, Point),
    color_range: ([f64; 3], [f64; 3]),
    palette: Vec<Rgb>,
    attributes: Attributes,
    canvas: Canvas,
    pictures: usize,
}

struct Params<'a> {
    data: &'a [u8],
    position: usize,
    precision: Precision,
}

impl Params<'_> {
    fn bytes(&mut self, count: usize) -> Result<&[u8], BoxError> {
        let end = self
            .position
            .checked_add(count)
            .ok_or("a CGM element is too long")?;
        let slice = self
            .data
            .get(self.position..end)
            .ok_or("a CGM element ends early")?;
        self.position = end;
        Ok(slice)
    }

    fn unsigned(&mut self, bits: usize) -> Result<u64, BoxError> {
        Ok(self
            .bytes(bits.div_ceil(8).clamp(1, 8))?
            .iter()
            .fold(0u64, |value, byte| value << 8 | u64::from(*byte)))
    }

    fn signed(&mut self, bits: usize) -> Result<i64, BoxError> {
        let width = bits.div_ceil(8).clamp(1, 8) * 8;
        let value = self.unsigned(bits)?;
        let shift = 64 - u32::try_from(width)?;
        Ok(i64::from_ne_bytes((value << shift).to_ne_bytes()) >> shift)
    }

    fn integer(&mut self) -> Result<i64, BoxError> {
        self.signed(self.precision.integer)
    }

    fn enumeration(&mut self) -> Result<i64, BoxError> {
        self.signed(16)
    }

    fn real_as(&mut self, format: Real) -> Result<f64, BoxError> {
        Ok(match format {
            Real::Fixed32 => {
                let whole = self.signed(16)?;
                let fraction = self.unsigned(16)?;
                f64::from(i32::try_from(whole)?) + f64::from(u32::try_from(fraction)?) / 65536.0
            }
            Real::Fixed64 => {
                let whole = self.signed(32)?;
                let fraction = self.unsigned(32)?;
                f64::from(i32::try_from(whole)?)
                    + f64::from(u32::try_from(fraction)?) / 4_294_967_296.0
            }
            Real::Float32 => f64::from(f32::from_bits(u32::try_from(self.unsigned(32)?)?)),
            Real::Float64 => f64::from_bits(self.unsigned(64)?),
        })
    }

    fn real(&mut self) -> Result<f64, BoxError> {
        self.real_as(self.precision.real)
    }

    fn vdc(&mut self) -> Result<f64, BoxError> {
        if self.precision.vdc_real {
            self.real_as(self.precision.vdc_float)
        } else {
            let value = self.signed(self.precision.vdc_integer)?;
            Ok(f64::from(i32::try_from(value)?))
        }
    }

    fn point(&mut self) -> Result<Point, BoxError> {
        Ok(Point::new(self.vdc()?, self.vdc()?))
    }

    fn points(&mut self) -> Vec<Point> {
        let mut list = Vec::new();
        while self.position < self.data.len() {
            match self.point() {
                Ok(point) => list.push(point),
                Err(_) => break,
            }
        }
        list
    }

    fn string(&mut self) -> Result<String, BoxError> {
        let mut length = usize::from(*self.bytes(1)?.first().unwrap_or(&0));
        if length == 255 {
            length = usize::try_from(self.unsigned(16)? & 0x7FFF)?;
        }
        let bytes = self.bytes(length.min(self.data.len().saturating_sub(self.position)))?;
        Ok(bytes.iter().map(|byte| char::from(*byte)).collect())
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.position)
    }
}

fn real_format(form: i64, whole: i64, fraction: i64) -> Real {
    match (form, whole, fraction) {
        (0, 12, 52) => Real::Float64,
        (0, _, _) => Real::Float32,
        (_, 32, 32) => Real::Fixed64,
        _ => Real::Fixed32,
    }
}

fn bits(value: i64) -> usize {
    usize::try_from(value)
        .ok()
        .filter(|bits| matches!(bits, 8 | 16 | 24 | 32))
        .unwrap_or(16)
}

fn elements(input: &[u8]) -> impl Iterator<Item = (u16, u16, Vec<u8>)> + '_ {
    let mut position = 0usize;
    (0..MAX_RECORDS).map_while(move |_| {
        let header = u16::from_be_bytes([*input.get(position)?, *input.get(position + 1)?]);
        position += 2;
        let (class, id) = (header >> 12, (header >> 5) & 0x7F);
        let mut length = header & 0x1F;
        let mut data = Vec::new();
        let mut partitioned = length == LONG_FORM;
        if !partitioned {
            data.extend_from_slice(input.get(position..position + usize::from(length))?);
            position += usize::from(length) + usize::from(length % 2);
        }
        while partitioned {
            let word = u16::from_be_bytes([*input.get(position)?, *input.get(position + 1)?]);
            position += 2;
            partitioned = word & PARTITION_FLAG != 0;
            length = word & !PARTITION_FLAG;
            data.extend_from_slice(input.get(position..position + usize::from(length))?);
            position += usize::from(length) + usize::from(length % 2);
        }
        Some((class, id, data))
    })
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    if input.starts_with(b"BEGMF") || input.starts_with(b"begmf") {
        return Err("clear-text CGM is not supported, only the binary encoding".into());
    }
    let mut cgm = Cgm::new();
    if !matches!(elements(input).next(), Some((0, 1, _))) {
        return Err("this is not a binary CGM file".into());
    }
    for (class, id, data) in elements(input) {
        if !cgm.element(class, id, &data)? {
            break;
        }
    }
    cgm.finish()
}

impl Cgm {
    fn finish(self) -> Result<Vec<u8>, BoxError> {
        let (first, second) = self.extent;
        let frame = Rect::spanning(
            Point::default(),
            Point::new((second.x - first.x).abs(), (second.y - first.y).abs()),
        );
        self.canvas.finish(Some(frame))
    }

    fn new() -> Self {
        Self {
            precision: Precision {
                integer: 16,
                real: Real::Fixed32,
                index: 16,
                color: 8,
                color_index: 8,
                vdc_real: false,
                vdc_integer: 16,
                vdc_float: Real::Fixed32,
            },
            direct: false,
            scaled_line: true,
            scaled_edge: true,
            extent: (Point::default(), Point::new(DEFAULT_EXTENT, DEFAULT_EXTENT)),
            color_range: ([0.0; 3], [255.0; 3]),
            palette: DEFAULT_PALETTE.to_vec(),
            attributes: Attributes {
                line_color: Rgb::BLACK,
                line_width: 1.0,
                fill_color: Rgb::BLACK,
                interior: Interior::Hollow,
                edge_color: Rgb::BLACK,
                edge_width: 1.0,
                edge_visible: false,
                text_color: Rgb::BLACK,
                text_height: None,
                text_angle: 0.0,
            },
            canvas: Canvas::new(),
            pictures: 0,
        }
    }

    fn params<'a>(&self, data: &'a [u8]) -> Params<'a> {
        Params {
            data,
            position: 0,
            precision: self.precision,
        }
    }

    fn device(&self) -> Matrix {
        let (first, second) = self.extent;
        let sx = if second.x >= first.x { 1.0 } else { -1.0 };
        let sy = if second.y >= first.y { -1.0 } else { 1.0 };
        let (width, height) = ((second.x - first.x).abs(), (second.y - first.y).abs());
        Matrix::translate(-first.x, -first.y)
            .then(Matrix::scale(sx, sy))
            .then(Matrix::translate(
                if sx < 0.0 { width } else { 0.0 },
                if sy < 0.0 { height } else { 0.0 },
            ))
    }

    fn nominal(&self) -> f64 {
        let (first, second) = self.extent;
        (second.x - first.x).abs().max((second.y - first.y).abs()) * NOMINAL_WIDTH
    }

    fn element(&mut self, class: u16, id: u16, data: &[u8]) -> Result<bool, BoxError> {
        match (class, id) {
            (0, 2 | 5) => return Ok(false),
            (0, 3) => {
                self.pictures += 1;
                return Ok(self.pictures == 1);
            }
            (1, _) => self.metafile_descriptor(id, data)?,
            (2, _) => self.picture_descriptor(id, data)?,
            (3, 1) => self.precision.vdc_integer = bits(self.params(data).integer()?),
            (3, 2) => {
                let mut params = self.params(data);
                self.precision.vdc_float =
                    real_format(params.enumeration()?, params.integer()?, params.integer()?);
            }
            (4, _) => self.primitive(id, data)?,
            (5, _) => self.attribute(id, data)?,
            _ => {}
        }
        Ok(true)
    }

    fn metafile_descriptor(&mut self, id: u16, data: &[u8]) -> Result<(), BoxError> {
        let mut params = self.params(data);
        match id {
            3 => self.precision.vdc_real = params.enumeration()? == 1,
            4 => self.precision.integer = bits(params.integer()?),
            5 => {
                self.precision.real =
                    real_format(params.enumeration()?, params.integer()?, params.integer()?);
            }
            6 => self.precision.index = bits(params.integer()?),
            7 => self.precision.color = bits(params.integer()?),
            8 => self.precision.color_index = bits(params.integer()?),
            10 => {
                let mut channel = || -> Result<f64, BoxError> {
                    Ok(f64::from(u32::try_from(
                        params.unsigned(self.precision.color)?,
                    )?))
                };
                let low = [channel()?, channel()?, channel()?];
                let high = [channel()?, channel()?, channel()?];
                self.color_range = (low, high);
            }
            _ => {}
        }
        Ok(())
    }

    fn picture_descriptor(&mut self, id: u16, data: &[u8]) -> Result<(), BoxError> {
        let mut params = self.params(data);
        match id {
            2 => self.direct = params.enumeration()? == 1,
            3 => self.scaled_line = params.enumeration()? == 1,
            5 => self.scaled_edge = params.enumeration()? == 1,
            6 => self.extent = (params.point()?, params.point()?),
            7 => {
                let color = self.direct_color(&mut params)?;
                let (first, second) = self.extent;
                let path = Path::rect(first, second).transform(self.device());
                self.canvas.draw(&path, &Style::filled(color))?;
            }
            _ => {}
        }
        Ok(())
    }

    fn direct_color(&self, params: &mut Params<'_>) -> Result<Rgb, BoxError> {
        let (low, high) = self.color_range;
        let mut channel = |index: usize| -> Result<f64, BoxError> {
            let value = f64::from(u32::try_from(params.unsigned(self.precision.color)?)?);
            let (low, high) = (low[index], high[index]);
            Ok((value - low) / (high - low).max(1.0))
        };
        Ok(Rgb::from_unit(channel(0)?, channel(1)?, channel(2)?))
    }

    fn color(&self, params: &mut Params<'_>) -> Result<Rgb, BoxError> {
        if self.direct {
            return self.direct_color(params);
        }
        let index = usize::try_from(params.unsigned(self.precision.color_index)?)?;
        Ok(self.palette.get(index).copied().unwrap_or(Rgb::BLACK))
    }

    fn attribute(&mut self, id: u16, data: &[u8]) -> Result<(), BoxError> {
        let mut params = self.params(data);
        let nominal = self.nominal();
        let attributes = &mut self.attributes;
        match id {
            3 => {
                attributes.line_width = if self.scaled_line {
                    params.real()? * nominal
                } else {
                    params.vdc()?
                }
            }
            28 => {
                attributes.edge_width = if self.scaled_edge {
                    params.real()? * nominal
                } else {
                    params.vdc()?
                }
            }
            15 => attributes.text_height = Some(params.vdc()?),
            16 => {
                let (_, _, x, y) = (params.vdc()?, params.vdc()?, params.vdc()?, params.vdc()?);
                attributes.text_angle = y.atan2(x);
            }
            22 => {
                attributes.interior = match params.enumeration()? {
                    0 => Interior::Hollow,
                    4 => Interior::Empty,
                    _ => Interior::Solid,
                };
            }
            30 => attributes.edge_visible = params.enumeration()? == 1,
            34 => self.color_table(&mut params)?,
            4 | 14 | 23 | 29 => {
                let color = self.color(&mut params)?;
                let attributes = &mut self.attributes;
                match id {
                    4 => attributes.line_color = color,
                    14 => attributes.text_color = color,
                    23 => attributes.fill_color = color,
                    _ => attributes.edge_color = color,
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn color_table(&mut self, params: &mut Params<'_>) -> Result<(), BoxError> {
        let start = usize::try_from(params.unsigned(self.precision.color_index)?)?;
        let size = self.precision.color.div_ceil(8) * 3;
        let mut index = start;
        while params.remaining() >= size && index < MAX_RECORDS {
            let color = self.direct_color(params)?;
            if self.palette.len() <= index {
                self.palette.resize(index + 1, Rgb::BLACK);
            }
            if let Some(slot) = self.palette.get_mut(index) {
                *slot = color;
            }
            index += 1;
        }
        Ok(())
    }

    fn line_style(&self) -> Style {
        Style::stroked(
            self.attributes.line_color,
            self.attributes.line_width.max(0.0),
        )
    }

    fn area_style(&self) -> Style {
        let attributes = &self.attributes;
        let edge = attributes.edge_visible.then_some(Stroke {
            color: attributes.edge_color,
            width: attributes.edge_width.max(0.0),
        });
        match attributes.interior {
            Interior::Solid => Style {
                fill: Some(attributes.fill_color),
                rule: FillRule::EvenOdd,
                stroke: edge,
            },
            Interior::Hollow => Style {
                fill: None,
                rule: FillRule::EvenOdd,
                stroke: edge.or(Some(Stroke {
                    color: attributes.fill_color,
                    width: self.nominal(),
                })),
            },
            Interior::Empty => Style {
                fill: None,
                rule: FillRule::EvenOdd,
                stroke: edge,
            },
        }
    }

    fn draw(&mut self, path: &Path, style: &Style) -> Result<(), BoxError> {
        let device = self.device();
        let mut style = *style;
        if let Some(stroke) = style.stroke.as_mut() {
            stroke.width = if stroke.width > 0.0 {
                stroke.width
            } else {
                self.nominal()
            };
        }
        self.canvas.draw(&path.transform(device), &style)
    }

    fn primitive(&mut self, id: u16, data: &[u8]) -> Result<(), BoxError> {
        let mut params = self.params(data);
        match id {
            1 => self.draw(&Path::polyline(params.points(), false), &self.line_style())?,
            2 => {
                let mut path = Path::new();
                params.points().as_chunks::<2>().0.iter().for_each(|pair| {
                    path.move_to(pair[0]);
                    path.line_to(pair[1]);
                });
                self.draw(&path, &self.line_style())?;
            }
            4 | 5 => self.text(id, &mut params)?,
            7 => self.draw(&Path::polyline(params.points(), true), &self.area_style())?,
            8 => self.polygon_set(&mut params)?,
            11 => {
                let (first, second) = (params.point()?, params.point()?);
                self.draw(&Path::rect(first, second), &self.area_style())?;
            }
            12 => {
                let center = params.point()?;
                let radius = params.vdc()?;
                self.draw(
                    &Path::ellipse(center, Point::new(radius, radius)),
                    &self.area_style(),
                )?;
            }
            13 | 14 => self.arc_three_point(id == 14, &mut params)?,
            15 | 16 => self.arc_center(id == 16, &mut params)?,
            17..=19 => self.elliptical(id, &mut params)?,
            _ => {}
        }
        Ok(())
    }

    fn polygon_set(&mut self, params: &mut Params<'_>) -> Result<(), BoxError> {
        let mut path = Path::new();
        let mut fresh = true;
        while params.remaining() > 0 {
            let point = params.point()?;
            let flag = params.enumeration()?;
            if fresh {
                path.move_to(point);
                fresh = false;
            } else {
                path.line_to(point);
            }
            if flag >= 2 {
                path.close();
                fresh = true;
            }
        }
        self.draw(&path, &self.area_style())
    }

    fn text(&mut self, id: u16, params: &mut Params<'_>) -> Result<(), BoxError> {
        if id == 5 {
            params.vdc()?;
            params.vdc()?;
        }
        let at = params.point()?;
        params.enumeration()?;
        let content = params.string()?;
        let (first, second) = self.extent;
        let height = self.attributes.text_height.unwrap_or_else(|| {
            (second.y - first.y).abs().max((second.x - first.x).abs()) * DEFAULT_TEXT
        });
        let device = self.device();
        let origin = device.apply(at);
        let direction = device.apply_vector(Point::new(
            self.attributes.text_angle.cos(),
            self.attributes.text_angle.sin(),
        ));
        let placement = Matrix::rotate(direction.y.atan2(direction.x))
            .then(Matrix::translate(origin.x, origin.y));
        self.canvas.text(&Text {
            content: &content,
            placement,
            size: height * device.length_scale(),
            color: self.attributes.text_color,
            font: None,
            anchor: Anchor::Start,
            bold: false,
            italic: false,
        })
    }

    fn arc_three_point(&mut self, closed: bool, params: &mut Params<'_>) -> Result<(), BoxError> {
        let (start, middle, end) = (params.point()?, params.point()?, params.point()?);
        let close = if closed {
            Some(params.enumeration()?)
        } else {
            None
        };
        let Some(arc) = Arc::through(start, middle, end) else {
            return self.draw(
                &Path::polyline([start, middle, end], false),
                &self.line_style(),
            );
        };
        let mut path = Path::new();
        path.arc(arc);
        self.finish_arc((path, arc.center), close)
    }

    fn arc_center(&mut self, closed: bool, params: &mut Params<'_>) -> Result<(), BoxError> {
        let center = params.point()?;
        let (sx, sy, ex, ey) = (params.vdc()?, params.vdc()?, params.vdc()?, params.vdc()?);
        let radius = params.vdc()?;
        let close = if closed {
            Some(params.enumeration()?)
        } else {
            None
        };
        let start = sy.atan2(sx);
        let sweep = (ey.atan2(ex) - start).rem_euclid(TAU);
        let mut path = Path::new();
        path.arc(Arc {
            center,
            radii: Point::new(radius, radius),
            start,
            sweep: if sweep == 0.0 { TAU } else { sweep },
        });
        self.finish_arc((path, center), close)
    }

    fn elliptical(&mut self, id: u16, params: &mut Params<'_>) -> Result<(), BoxError> {
        let (center, first, second) = (params.point()?, params.point()?, params.point()?);
        let axes = Matrix::new(
            first.x - center.x,
            first.y - center.y,
            second.x - center.x,
            second.y - center.y,
            center.x,
            center.y,
        );
        if id == 17 {
            return self.draw(
                &Path::ellipse(Point::default(), Point::new(1.0, 1.0)).transform(axes),
                &self.area_style(),
            );
        }
        let (sx, sy, ex, ey) = (params.vdc()?, params.vdc()?, params.vdc()?, params.vdc()?);
        let close = if id == 19 {
            Some(params.enumeration()?)
        } else {
            None
        };
        let inverse = axes.inverse().unwrap_or(Matrix::IDENTITY);
        let unit = |x: f64, y: f64| {
            let vector = inverse.apply_vector(Point::new(x, y));
            vector.y.atan2(vector.x)
        };
        let start = unit(sx, sy);
        let sweep = (unit(ex, ey) - start).rem_euclid(TAU);
        let mut path = Path::new();
        path.arc(Arc {
            center: Point::default(),
            radii: Point::new(1.0, 1.0),
            start,
            sweep,
        });
        self.finish_arc((path.transform(axes), center), close)
    }

    fn finish_arc(
        &mut self,
        (mut path, center): (Path, Point),
        close: Option<i64>,
    ) -> Result<(), BoxError> {
        match close {
            None => self.draw(&path, &self.line_style()),
            Some(kind) => {
                if kind == 0 {
                    path.line_to(center);
                }
                path.close();
                self.draw(&path, &self.area_style())
            }
        }
    }
}
