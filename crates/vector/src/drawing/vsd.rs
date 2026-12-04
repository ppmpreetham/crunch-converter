use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};

use cfb::CompoundFile;
use crunch_core::BoxError;

use super::preview;
use crate::bytes::{f64_le, slice, u16_le, u32_le, usize_le};
use crate::config::{MAX_ENTRY_SIZE, MAX_NESTING, MAX_RECORDS};
use crate::geometry::{Arc, FillRule, Matrix, Path, Point};
use crate::svg::{Anchor, Canvas, Rect, Rgb, Stroke, Style, Text};

const DOCUMENT_STREAM: &str = "VisioDocument";
const MAGIC: &[u8] = b"Visio (TM) Drawing\r\n";
const VERSION_OFFSET: usize = 0x1A;
const TRAILER_OFFSET: usize = 0x24;
const POINTER_SIZE: usize = 18;
const CHUNK_HEADER: usize = 19;
const NONE_ID: u32 = 0xFFFF_FFFF;
const PIXELS_PER_INCH: f64 = 96.0;
const DEFAULT_LINE_WIDTH: f64 = 0.01;
const TEXT_SIZE: f64 = 12.0;
const RING_SIZE: usize = 4096;

const COLORS: u32 = 0x16;
const STYLES: u32 = 0x1a;
const STENCILS: u32 = 0x1d;
const PAGE: u32 = 0x15;
const SHAPE_GROUP: u32 = 0x47;
const SHAPE_SHAPE: u32 = 0x48;
const STYLE_SHEET: u32 = 0x4a;
const SHAPE_FOREIGN: u32 = 0x4e;
const TEXT: u32 = 0x0e;
const LINE: u32 = 0x85;
const FILL_AND_SHADOW: u32 = 0x86;
const GEOMETRY: u32 = 0x89;
const MOVE_TO: u32 = 0x8a;
const LINE_TO: u32 = 0x8b;
const ARC_TO: u32 = 0x8c;
const ELLIPSE: u32 = 0x8f;
const ELLIPTICAL_ARC_TO: u32 = 0x90;
const PAGE_PROPS: u32 = 0x92;
const XFORM_DATA: u32 = 0x9b;
const POLYLINE_TO: u32 = 0xc1;
const NURBS_TO: u32 = 0xc3;
const SHAPE_DATA: u32 = 0xd1;
const POLYLINE_DATA: u8 = 0x80;
const NURBS_DATA: u8 = 0x82;
const USE_NURBS_DATA: u8 = 0x8a;
const USE_POLYLINE_DATA: u8 = 0x8b;

#[derive(Clone, Copy)]
struct Pointer {
    kind: u32,
    offset: usize,
    length: usize,
    format: u16,
}

#[derive(Clone, Copy)]
struct XForm {
    pin: Point,
    size: Point,
    local_pin: Point,
    angle: f64,
    flip: (bool, bool),
}

#[derive(Clone, Copy)]
struct LineStyle {
    width: f64,
    color: Rgb,
    visible: bool,
}

#[derive(Clone, Copy)]
enum Row {
    Move(Point),
    Line(Point),
    Arc(Point, f64),
    Elliptical(Point, Point, f64, f64),
    Ellipse(Point, Point, Point),
    Data(Point, u32),
}

#[derive(Default)]
struct Geometry {
    no_fill: bool,
    no_line: bool,
    rows: Vec<Row>,
}

#[derive(Clone, Copy)]
struct FillStyle(Option<Rgb>);

#[derive(Default)]
struct Sheet {
    parent: Option<u32>,
    xform: Option<XForm>,
    line: Option<LineStyle>,
    fill: Option<FillStyle>,
    line_style: Option<u32>,
    fill_style: Option<u32>,
    geometries: Vec<Geometry>,
    data: HashMap<u32, Vec<Point>>,
    text: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Shape(u32),
    Style(u32),
    Nobody,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Page,
    Styles,
    Other,
}

struct Visio<'a> {
    document: &'a [u8],
    version: u8,
    palette: Vec<Rgb>,
    shapes: Vec<(u32, Sheet)>,
    styles: HashMap<u32, Sheet>,
    owner: Owner,
    page_size: Point,
    scale: f64,
    page_done: bool,
    visited: HashSet<usize>,
}

fn decompress(input: &[u8]) -> Vec<u8> {
    let mut ring = [0u8; RING_SIZE];
    let mut output = Vec::new();
    let mut position = 0usize;
    let mut index = 0usize;
    while index < input.len() && output.len() < input.len().saturating_mul(16) {
        let Some(&flags) = input.get(index) else {
            break;
        };
        index += 1;
        for bit in 0..8 {
            if index >= input.len() {
                break;
            }
            if flags & (1 << bit) != 0 {
                let byte = input[index];
                index += 1;
                ring[position % RING_SIZE] = byte;
                output.push(byte);
                position += 1;
            } else {
                let (Some(&low), Some(&high)) = (input.get(index), input.get(index + 1)) else {
                    break;
                };
                index += 2;
                let length = usize::from(high & 0x0F) + 3;
                let mut source = usize::from(high & 0xF0) << 4 | usize::from(low);
                source = if source > 4078 {
                    source - 4078
                } else {
                    source + 18
                };
                for step in 0..length {
                    let byte = ring[(source + step) % RING_SIZE];
                    ring[(position + step) % RING_SIZE] = byte;
                    output.push(byte);
                }
                position += length;
            }
        }
    }
    output
}

fn pointer(data: &[u8], offset: usize) -> Result<Pointer, BoxError> {
    Ok(Pointer {
        kind: u32_le(data, offset)?,
        offset: usize_le(data, offset + 8)?,
        length: usize_le(data, offset + 12)?,
        format: u16_le(data, offset + 16)?,
    })
}

fn unit_double(data: &[u8], offset: usize) -> f64 {
    f64_le(data, offset)
        .ok()
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
}

fn point(data: &[u8], offset: usize) -> Point {
    Point::new(unit_double(data, offset), unit_double(data, offset + 9))
}

fn read_stream(file: &mut CompoundFile<Cursor<&[u8]>>, name: &str) -> Result<Vec<u8>, BoxError> {
    let mut bytes = Vec::new();
    file.open_stream(name)?
        .take(MAX_ENTRY_SIZE)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut file = CompoundFile::open(Cursor::new(input))?;
    let document = read_stream(&mut file, DOCUMENT_STREAM)?;
    match render(&document) {
        Ok(svg) => Ok(svg),
        Err(error) => read_stream(&mut file, "\u{5}SummaryInformation")
            .and_then(|summary| preview::summary_thumbnail(&summary))
            .map_err(|_| error),
    }
}

fn render(document: &[u8]) -> Result<Vec<u8>, BoxError> {
    if !document.starts_with(MAGIC) {
        return Err("the VisioDocument stream has no Visio signature".into());
    }
    let version = *document
        .get(VERSION_OFFSET)
        .ok_or("the Visio header is short")?;
    if !matches!(version, 6 | 11) {
        return Err(format!("Visio version {version} drawings are not supported").into());
    }
    let mut visio = Visio {
        document,
        version,
        palette: Vec::new(),
        shapes: Vec::new(),
        styles: HashMap::new(),
        owner: Owner::Nobody,
        page_size: Point::default(),
        scale: 1.0,
        page_done: false,
        visited: HashSet::new(),
    };
    let trailer = pointer(document, TRAILER_OFFSET)?;
    visio.walk(trailer, 0, 0, Context::Other)?;
    visio.draw()
}

impl Visio<'_> {
    fn open(&self, pointer: Pointer) -> Result<Vec<u8>, BoxError> {
        let raw = slice(self.document, pointer.offset, pointer.length)?;
        Ok(if pointer.format & 2 == 0 {
            raw.to_vec()
        } else {
            decompress(raw)
        })
    }

    fn children(stream: &[u8], shift: usize) -> Result<Vec<Pointer>, BoxError> {
        let offset = usize_le(stream, shift)?;
        let list = (offset + shift)
            .checked_sub(4)
            .ok_or("a Visio pointer list is misplaced")?;
        let count = usize_le(stream, list + 4)?.min(MAX_RECORDS);
        (0..count)
            .map(|index| pointer(stream, list + 12 + index * POINTER_SIZE))
            .collect()
    }

    fn walk(
        &mut self,
        pointer: Pointer,
        index: usize,
        depth: usize,
        context: Context,
    ) -> Result<(), BoxError> {
        if depth > MAX_NESTING || pointer.kind == 0 || pointer.kind == STENCILS {
            return Ok(());
        }
        let context = match pointer.kind {
            PAGE if self.page_done || pointer.format & 1 == 0 => return Ok(()),
            PAGE => Context::Page,
            STYLES => Context::Styles,
            _ => context,
        };
        let stream = self.open(pointer)?;
        let shift = if pointer.format & 2 == 0 { 0 } else { 4 };
        match pointer.format >> 4 {
            0x0 | 0x4 | 0x5 => {
                if pointer.kind == COLORS {
                    self.palette(stream.get(shift..).unwrap_or_default());
                }
                if pointer.format >> 4 == 0x5
                    && pointer.kind != COLORS
                    && self.visited.insert(pointer.offset)
                {
                    for (child_index, child) in
                        Self::children(&stream, shift)?.into_iter().enumerate()
                    {
                        self.walk(child, child_index, depth + 1, context)?;
                    }
                }
            }
            0x8 | 0xc | 0xd if context != Context::Other => self.chunks(&stream, index, context)?,
            _ => {}
        }
        if pointer.kind == PAGE {
            self.page_done = true;
        }
        Ok(())
    }

    fn palette(&mut self, blob: &[u8]) {
        let count = usize::from(blob.get(2).copied().unwrap_or(0));
        self.palette = (0..count)
            .filter_map(|index| blob.get(4 + index * 4..7 + index * 4))
            .map(|rgb| Rgb::new(rgb[0], rgb[1], rgb[2]))
            .collect();
    }

    fn trailer(&self, kind: u32, list: u32, level: u16, unknown: u8) -> usize {
        if self.version == 6 {
            let listed = list != 0
                || matches!(
                    kind,
                    0x76 | 0x73
                        | 0x72
                        | 0x71
                        | 0x70
                        | 0x6f
                        | 0x6e
                        | 0x6d
                        | 0x6c
                        | 0x6b
                        | 0x6a
                        | 0x69
                        | 0x68
                        | 0x67
                        | 0x66
                        | 0x65
                        | 0x64
                        | 0x2c
                        | 0x0d
                );
            return if matches!(kind, 0x1f | 0xc9) || !listed {
                0
            } else {
                8
            };
        }
        let mut trailer = 0;
        if list != 0 || matches!(kind, 0x71 | 0x70 | 0x6b | 0x6a | 0x69 | 0x66 | 0x65 | 0x2c) {
            trailer += 8;
        }
        if list != 0
            || (level == 2 && unknown == 0x55)
            || (level == 2 && unknown == 0x54 && kind == 0xaa)
            || (level == 3 && unknown != 0x50 && unknown != 0x54)
        {
            trailer += 4;
        }
        if matches!(
            kind,
            0x64 | 0x65
                | 0x66
                | 0x69
                | 0x6a
                | 0x6b
                | 0x6f
                | 0x71
                | 0x92
                | 0xa9
                | 0xb4
                | 0xb6
                | 0xb9
                | 0xc7
        ) && trailer != 12
            && trailer != 4
        {
            trailer += 4;
        }
        if matches!(kind, 0x1f | 0xc9 | 0x2d | 0xd1) {
            0
        } else {
            trailer
        }
    }

    fn chunks(
        &mut self,
        stream: &[u8],
        stream_index: usize,
        context: Context,
    ) -> Result<(), BoxError> {
        let mut offset = 0usize;
        for _ in 0..MAX_RECORDS {
            while stream.get(offset) == Some(&0) {
                offset += 1;
            }
            if offset + CHUNK_HEADER > stream.len() {
                break;
            }
            let kind = u32_le(stream, offset)?;
            let id = u32_le(stream, offset + 4)?;
            let list = u32_le(stream, offset + 8)?;
            let length = usize_le(stream, offset + 12)?;
            let level = u16_le(stream, offset + 16)?;
            let unknown = stream.get(offset + 18).copied().unwrap_or(0);
            let start = offset + CHUNK_HEADER;
            let data = stream
                .get(start..start.saturating_add(length).min(stream.len()))
                .unwrap_or_default();
            let id = if id == NONE_ID {
                u32::try_from(stream_index)?
            } else {
                id
            };
            self.chunk(kind, id, data, context);
            offset = start + length + self.trailer(kind, list, level, unknown);
        }
        Ok(())
    }

    fn sheet(&mut self) -> Option<&mut Sheet> {
        match self.owner {
            Owner::Shape(id) => self
                .shapes
                .iter_mut()
                .rev()
                .find(|(shape, _)| *shape == id)
                .map(|(_, sheet)| sheet),
            Owner::Style(id) => self.styles.get_mut(&id),
            Owner::Nobody => None,
        }
    }

    fn reference(data: &[u8], offset: usize) -> Option<u32> {
        u32_le(data, offset)
            .ok()
            .filter(|value| *value != NONE_ID && *value != 0)
    }

    fn chunk(&mut self, kind: u32, id: u32, data: &[u8], context: Context) {
        match kind {
            SHAPE_GROUP | SHAPE_SHAPE | SHAPE_FOREIGN if context == Context::Page => {
                let sheet = Sheet {
                    parent: Self::reference(data, 10),
                    fill_style: Self::reference(data, 34),
                    line_style: Self::reference(data, 42),
                    ..Sheet::default()
                };
                self.shapes.push((id, sheet));
                self.owner = Owner::Shape(id);
            }
            STYLE_SHEET => {
                let sheet = Sheet {
                    line_style: Self::reference(data, 0x22),
                    fill_style: Self::reference(data, 0x2a),
                    ..Sheet::default()
                };
                self.styles.insert(id, sheet);
                self.owner = Owner::Style(id);
            }
            PAGE_PROPS => {
                self.page_size = point(data, 1);
                let page_scale = unit_double(data, 37);
                let drawing_scale = unit_double(data, 46);
                if page_scale != 0.0 && drawing_scale != 0.0 {
                    self.scale = (page_scale / drawing_scale).abs();
                }
            }
            LINE => self.line(data),
            FILL_AND_SHADOW => self.fill(data),
            _ => self.shape_chunk(kind, id, data),
        }
    }

    fn line(&mut self, data: &[u8]) {
        let style = LineStyle {
            width: unit_double(data, 1),
            color: data
                .get(10..13)
                .map_or(Rgb::BLACK, |rgb| Rgb::new(rgb[0], rgb[1], rgb[2])),
            visible: data.get(14).is_some_and(|pattern| *pattern != 0),
        };
        if let Some(sheet) = self.sheet() {
            sheet.line = Some(style);
        }
    }

    fn fill(&mut self, data: &[u8]) {
        let foreground = data.get(1..5).unwrap_or_default();
        let background = data.get(6..10).unwrap_or_default();
        let index = usize::from(data.first().copied().unwrap_or(0));
        let color = if foreground.iter().chain(background).all(|byte| *byte == 0) {
            self.palette.get(index).copied().unwrap_or(Rgb::BLACK)
        } else {
            foreground
                .get(..3)
                .map_or(Rgb::BLACK, |rgb| Rgb::new(rgb[0], rgb[1], rgb[2]))
        };
        let pattern = data.get(10).copied().unwrap_or(0);
        if let Some(sheet) = self.sheet() {
            sheet.fill = Some(FillStyle((pattern != 0).then_some(color)));
        }
    }

    fn shape_chunk(&mut self, kind: u32, id: u32, data: &[u8]) {
        let version = self.version;
        let Some(sheet) = self.sheet() else {
            return;
        };
        let at = point(data, 1);
        let row = match kind {
            XFORM_DATA => {
                sheet.xform = Some(XForm {
                    pin: at,
                    size: point(data, 19),
                    local_pin: point(data, 37),
                    angle: unit_double(data, 55),
                    flip: (
                        data.get(63).is_some_and(|flag| *flag != 0),
                        data.get(64).is_some_and(|flag| *flag != 0),
                    ),
                });
                return;
            }
            GEOMETRY => {
                let flags = data.first().copied().unwrap_or(0);
                sheet.geometries.push(Geometry {
                    no_fill: flags & 1 != 0,
                    no_line: flags & 2 != 0,
                    rows: Vec::new(),
                });
                if flags & 4 != 0 {
                    sheet.geometries.pop();
                }
                return;
            }
            TEXT => {
                let body = data.get(8..).unwrap_or_default();
                sheet.text = Some(if version == 11 {
                    utf16(body)
                } else {
                    body.iter().map(|byte| char::from(*byte)).collect()
                });
                return;
            }
            SHAPE_DATA => {
                sheet.data.insert(id, shape_data(data, sheet.xform));
                return;
            }
            MOVE_TO => Row::Move(at),
            ARC_TO => Row::Arc(at, unit_double(data, 19)),
            ELLIPTICAL_ARC_TO => Row::Elliptical(
                at,
                point(data, 19),
                unit_double(data, 37),
                unit_double(data, 46),
            ),
            ELLIPSE => Row::Ellipse(at, point(data, 19), point(data, 37)),
            NURBS_TO if data.get(51) == Some(&USE_NURBS_DATA) => {
                Row::Data(at, u32_le(data, 55).unwrap_or(0))
            }
            POLYLINE_TO if data.get(19) == Some(&USE_POLYLINE_DATA) => {
                Row::Data(at, u32_le(data, 23).unwrap_or(0))
            }
            LINE_TO | NURBS_TO | POLYLINE_TO => Row::Line(at),
            _ => return,
        };
        if let Some(geometry) = sheet.geometries.last_mut() {
            geometry.rows.push(row);
        }
    }

    fn style_line(&self, sheet: &Sheet) -> LineStyle {
        let mut current = sheet.line;
        let mut parent = sheet.line_style;
        for _ in 0..MAX_NESTING {
            if let Some(line) = current {
                return line;
            }
            let Some(style) = parent.and_then(|id| self.styles.get(&id)) else {
                break;
            };
            current = style.line;
            parent = style.line_style;
        }
        LineStyle {
            width: DEFAULT_LINE_WIDTH,
            color: Rgb::BLACK,
            visible: true,
        }
    }

    fn style_fill(&self, sheet: &Sheet) -> Option<Rgb> {
        if let Some(FillStyle(fill)) = sheet.fill {
            return fill;
        }
        let mut current = sheet.fill_style;
        for _ in 0..MAX_NESTING {
            let style = current.and_then(|id| self.styles.get(&id))?;
            if let Some(FillStyle(fill)) = style.fill {
                return fill;
            }
            current = style.fill_style;
        }
        None
    }

    fn placement(&self, id: u32) -> Matrix {
        let mut matrix = Matrix::IDENTITY;
        let mut current = Some(id);
        for _ in 0..MAX_NESTING {
            let Some((_, sheet)) =
                current.and_then(|id| self.shapes.iter().find(|(shape, _)| *shape == id))
            else {
                break;
            };
            let Some(xform) = sheet.xform else {
                break;
            };
            let flip = Matrix::scale(
                if xform.flip.0 { -1.0 } else { 1.0 },
                if xform.flip.1 { -1.0 } else { 1.0 },
            );
            matrix = matrix
                .then(Matrix::translate(-xform.local_pin.x, -xform.local_pin.y))
                .then(flip)
                .then(Matrix::rotate(xform.angle))
                .then(Matrix::translate(xform.pin.x, xform.pin.y));
            current = sheet.parent.filter(|parent| Some(*parent) != current);
        }
        let factor = self.scale * PIXELS_PER_INCH;
        matrix.then(Matrix::new(
            factor,
            0.0,
            0.0,
            -factor,
            0.0,
            self.page_size.y * factor,
        ))
    }

    fn draw(&self) -> Result<Vec<u8>, BoxError> {
        let mut canvas = Canvas::new();
        for (id, sheet) in &self.shapes {
            let matrix = self.placement(*id);
            let line = self.style_line(sheet);
            let fill = self.style_fill(sheet);
            for geometry in &sheet.geometries {
                let (path, closed) = geometry_path(geometry, sheet);
                let style = Style {
                    fill: fill.filter(|_| closed && !geometry.no_fill),
                    rule: FillRule::EvenOdd,
                    stroke: (line.visible && !geometry.no_line).then(|| Stroke {
                        color: line.color,
                        width: (line.width * PIXELS_PER_INCH * self.scale).max(0.5),
                    }),
                };
                canvas.draw(&path.transform(matrix), &style)?;
            }
            if let (Some(text), Some(xform)) = (&sheet.text, sheet.xform) {
                let center = matrix.apply(Point::new(xform.size.x / 2.0, xform.size.y / 2.0));
                canvas.text(&Text {
                    content: text.trim(),
                    placement: Matrix::translate(center.x, center.y + TEXT_SIZE / 3.0),
                    size: TEXT_SIZE,
                    color: Rgb::BLACK,
                    font: None,
                    anchor: Anchor::Middle,
                    bold: false,
                    italic: false,
                })?;
            }
        }
        if canvas.is_empty() {
            return Err("the first Visio page has no geometry".into());
        }
        let factor = self.scale * PIXELS_PER_INCH;
        let frame = Rect::spanning(
            Point::default(),
            Point::new(self.page_size.x * factor, self.page_size.y * factor),
        );
        canvas.finish(Some(frame))
    }
}

fn utf16(bytes: &[u8]) -> String {
    char::decode_utf16(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|unit| *unit != 0),
    )
    .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
    .collect()
}

fn shape_data(data: &[u8], xform: Option<XForm>) -> Vec<Point> {
    let size = xform.map_or(Point::new(1.0, 1.0), |xform| xform.size);
    let (start, stride, count_at, types) = match data.first() {
        Some(&POLYLINE_DATA) => (22, 16, 18, 16),
        Some(&NURBS_DATA) => (32, 32, 28, 26),
        _ => return Vec::new(),
    };
    let relative = |offset: usize| data.get(offset).is_some_and(|kind| *kind == 0);
    let (relative_x, relative_y) = (relative(types), relative(types + 1));
    let count = usize_le(data, count_at).unwrap_or(0).min(MAX_RECORDS);
    (0..count)
        .map_while(|index| {
            let offset = start + index * stride;
            let x = f64_le(data, offset).ok()?;
            let y = f64_le(data, offset + 8).ok()?;
            Some(Point::new(
                if relative_x { x * size.x } else { x },
                if relative_y { y * size.y } else { y },
            ))
        })
        .collect()
}

fn geometry_path(geometry: &Geometry, sheet: &Sheet) -> (Path, bool) {
    let mut path = Path::new();
    for row in &geometry.rows {
        match *row {
            Row::Move(at) => path.move_to(at),
            Row::Line(at) => path.extend_to(at),
            Row::Arc(at, bow) => arc(&mut path, at, bow),
            Row::Elliptical(at, control, angle, ratio) => {
                elliptical(&mut path, at, control, angle, ratio);
            }
            Row::Ellipse(center, first, second) => {
                let axes = Matrix::new(
                    first.x - center.x,
                    first.y - center.y,
                    second.x - center.x,
                    second.y - center.y,
                    center.x,
                    center.y,
                );
                path.append(&Path::ellipse(Point::default(), Point::new(1.0, 1.0)).transform(axes));
            }
            Row::Data(at, id) => {
                sheet
                    .data
                    .get(&id)
                    .into_iter()
                    .flatten()
                    .for_each(|point| path.extend_to(*point));
                path.extend_to(at);
            }
        }
    }
    let closed = path_closed(&path);
    (path, closed)
}

fn path_closed(path: &Path) -> bool {
    let points: Vec<Point> = path.points().collect();
    match (points.first(), points.last()) {
        (Some(first), Some(last)) => {
            (first.x - last.x).abs() < 1e-6 && (first.y - last.y).abs() < 1e-6
        }
        _ => false,
    }
}

fn arc(path: &mut Path, end: Point, bow: f64) {
    let Some(start) = path.current() else {
        path.move_to(end);
        return;
    };
    if bow.abs() < f64::EPSILON {
        path.line_to(end);
        return;
    }
    let chord = (end.x - start.x).hypot(end.y - start.y);
    let radius = (4.0 * bow * bow + chord * chord) / (8.0 * bow.abs());
    path.arc_to(
        Point::new(radius, radius),
        0.0,
        bow.abs() > radius,
        bow > 0.0,
        end,
    );
}

fn elliptical(path: &mut Path, end: Point, control: Point, angle: f64, ratio: f64) {
    let Some(start) = path.current() else {
        path.move_to(end);
        return;
    };
    let ratio = if ratio.abs() > f64::EPSILON {
        ratio
    } else {
        1.0
    };
    let squash = Matrix::rotate(-angle).then(Matrix::scale(1.0, ratio));
    let Some(restore) = squash.inverse() else {
        path.line_to(end);
        return;
    };
    let (a, b, c) = (
        squash.apply(start),
        squash.apply(control),
        squash.apply(end),
    );
    let Some(arc) = Arc::through(a, b, c) else {
        path.line_to(end);
        return;
    };
    let mut piece = Path::new();
    piece.arc(arc);
    path.connect(&piece.transform(restore));
}
