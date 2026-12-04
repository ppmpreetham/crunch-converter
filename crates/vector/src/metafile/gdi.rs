use std::f64::consts::TAU;
use std::mem;

use crunch_core::BoxError;

use crate::config::{MAX_OBJECTS, MAX_SAVED_STATES};
use crate::geometry::{Arc, FillRule, Matrix, Path, Point};
use crate::svg::{Anchor, Canvas, Rect, Rgb, Stroke, Style, Text, dib_picture};

pub const STOCK_FLAG: u32 = 0x8000_0000;
const WHITE_BRUSH: u32 = 0;
const LTGRAY_BRUSH: u32 = 1;
const GRAY_BRUSH: u32 = 2;
const DKGRAY_BRUSH: u32 = 3;
const BLACK_BRUSH: u32 = 4;
const NULL_BRUSH: u32 = 5;
const WHITE_PEN: u32 = 6;
const BLACK_PEN: u32 = 7;
const NULL_PEN: u32 = 8;
const DC_BRUSH: u32 = 18;
const DC_PEN: u32 = 19;
const ALTERNATE: u32 = 1;
const TA_UPDATECP: u32 = 1;
const TA_RIGHT: u32 = 2;
const TA_CENTER: u32 = 6;
const TA_BOTTOM: u32 = 8;
const TA_BASELINE: u32 = 24;
const PS_STYLE_MASK: u32 = 0x0F;
const PS_NULL: u32 = 5;
const BS_SOLID: u32 = 0;
const BS_HATCHED: u32 = 2;
const DEFAULT_FONT_HEIGHT: f64 = 12.0;
const ASCENT: f64 = 0.8;
const DESCENT: f64 = 0.2;
const BOLD_WEIGHT: i32 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapMode {
    Text,
    LowMetric,
    HighMetric,
    LowEnglish,
    HighEnglish,
    Twips,
    Isotropic,
    Anisotropic,
}

#[derive(Clone, Copy, Debug)]
pub struct Pen {
    pub color: Rgb,
    pub width: f64,
    pub visible: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Brush {
    pub color: Option<Rgb>,
}

#[derive(Clone, Debug)]
pub struct Font {
    pub height: f64,
    pub escapement: f64,
    pub weight: i32,
    pub italic: bool,
    pub face: String,
}

#[derive(Clone, Debug)]
pub enum Object {
    Pen(Pen),
    Brush(Brush),
    Font(Font),
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArcKind {
    Arc,
    ArcTo,
    Chord,
    Pie,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldMode {
    Identity,
    Left,
    Right,
    Set,
}

#[derive(Clone, Debug)]
struct State {
    pen: Pen,
    brush: Brush,
    font: Font,
    text_color: Rgb,
    text_align: u32,
    rule: FillRule,
    map_mode: MapMode,
    window_org: Point,
    window_ext: Option<Point>,
    viewport_org: Point,
    viewport_ext: Option<Point>,
    world: Matrix,
    position: Point,
    clockwise: bool,
}

pub struct Gdi {
    state: State,
    saved: Vec<State>,
    objects: Vec<Option<Object>>,
    canvas: Canvas,
    recording: Option<Path>,
    finished: Option<Path>,
    open: Path,
    pixels_per_millimetre: f64,
}

impl MapMode {
    pub fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            1 => Self::Text,
            2 => Self::LowMetric,
            3 => Self::HighMetric,
            4 => Self::LowEnglish,
            5 => Self::HighEnglish,
            6 => Self::Twips,
            7 => Self::Isotropic,
            8 => Self::Anisotropic,
            _ => return None,
        })
    }

    fn millimetres_per_unit(self) -> Option<f64> {
        match self {
            Self::LowMetric => Some(0.1),
            Self::HighMetric => Some(0.01),
            Self::LowEnglish => Some(0.254),
            Self::HighEnglish => Some(0.0254),
            Self::Twips => Some(25.4 / 1440.0),
            Self::Text | Self::Isotropic | Self::Anisotropic => None,
        }
    }
}

impl Pen {
    pub fn new(style: u32, width: f64, color: Rgb) -> Self {
        Self {
            color,
            width,
            visible: style & PS_STYLE_MASK != PS_NULL,
        }
    }
}

impl Brush {
    pub fn new(style: u32, color: Rgb) -> Self {
        Self {
            color: matches!(style, BS_SOLID | BS_HATCHED).then_some(color),
        }
    }
}

impl Default for Font {
    fn default() -> Self {
        Self {
            height: DEFAULT_FONT_HEIGHT,
            escapement: 0.0,
            weight: 400,
            italic: false,
            face: String::new(),
        }
    }
}

fn stock(code: u32) -> Option<Object> {
    let brush = |color| Some(Object::Brush(Brush { color }));
    let pen = |color, visible| {
        Some(Object::Pen(Pen {
            color,
            width: 0.0,
            visible,
        }))
    };
    match code {
        WHITE_BRUSH => brush(Some(Rgb::WHITE)),
        LTGRAY_BRUSH => brush(Some(Rgb::new(0xC0, 0xC0, 0xC0))),
        GRAY_BRUSH => brush(Some(Rgb::new(0x80, 0x80, 0x80))),
        DKGRAY_BRUSH => brush(Some(Rgb::new(0x40, 0x40, 0x40))),
        BLACK_BRUSH | DC_BRUSH => brush(Some(Rgb::BLACK)),
        NULL_BRUSH => brush(None),
        WHITE_PEN => pen(Rgb::WHITE, true),
        BLACK_PEN | DC_PEN => pen(Rgb::BLACK, true),
        NULL_PEN => pen(Rgb::BLACK, false),
        9..=17 => Some(Object::Font(Font::default())),
        _ => None,
    }
}

pub fn ansi(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take_while(|byte| **byte != 0)
        .map(|byte| char::from(*byte))
        .collect()
}

fn parametric(center: Point, radii: Point, point: Point) -> f64 {
    ((point.y - center.y) / radii.y.max(f64::EPSILON))
        .atan2((point.x - center.x) / radii.x.max(f64::EPSILON))
}

impl Gdi {
    pub fn new(pixels_per_millimetre: f64) -> Self {
        Self {
            state: State {
                pen: Pen::new(0, 0.0, Rgb::BLACK),
                brush: Brush {
                    color: Some(Rgb::WHITE),
                },
                font: Font::default(),
                text_color: Rgb::BLACK,
                text_align: 0,
                rule: FillRule::EvenOdd,
                map_mode: MapMode::Text,
                window_org: Point::default(),
                window_ext: None,
                viewport_org: Point::default(),
                viewport_ext: None,
                world: Matrix::IDENTITY,
                position: Point::default(),
                clockwise: false,
            },
            saved: Vec::new(),
            objects: Vec::new(),
            canvas: Canvas::new(),
            recording: None,
            finished: None,
            open: Path::new(),
            pixels_per_millimetre,
        }
    }

    fn mapping(&self) -> Matrix {
        let state = &self.state;
        let scale = match (state.map_mode, state.window_ext, state.viewport_ext) {
            (MapMode::Anisotropic, Some(window), Some(viewport))
                if window.x != 0.0 && window.y != 0.0 =>
            {
                Point::new(viewport.x / window.x, viewport.y / window.y)
            }
            (MapMode::Isotropic, Some(window), Some(viewport))
                if window.x != 0.0 && window.y != 0.0 =>
            {
                let (x, y) = (viewport.x / window.x, viewport.y / window.y);
                let magnitude = x.abs().min(y.abs());
                Point::new(magnitude.copysign(x), magnitude.copysign(y))
            }
            (mode, _, _) => mode
                .millimetres_per_unit()
                .map_or(Point::new(1.0, 1.0), |unit| {
                    let factor = unit * self.pixels_per_millimetre;
                    Point::new(factor, -factor)
                }),
        };
        Matrix::translate(-state.window_org.x, -state.window_org.y)
            .then(Matrix::scale(scale.x, scale.y))
            .then(Matrix::translate(
                state.viewport_org.x,
                state.viewport_org.y,
            ))
    }

    pub fn transform(&self) -> Matrix {
        self.state.world.then(self.mapping())
    }

    fn device(&self, point: Point) -> Point {
        self.transform().apply(point)
    }

    pub fn set_map_mode(&mut self, code: u32) {
        if let Some(mode) = MapMode::from_code(code) {
            self.state.map_mode = mode;
        }
    }

    pub fn set_window_org(&mut self, point: Point) {
        self.state.window_org = point;
    }

    pub fn set_window_ext(&mut self, extent: Point) {
        self.state.window_ext = Some(extent);
    }

    pub fn set_viewport_org(&mut self, point: Point) {
        self.state.viewport_org = point;
    }

    pub fn set_viewport_ext(&mut self, extent: Point) {
        self.state.viewport_ext = Some(extent);
    }

    pub fn viewport_ext(&self) -> Option<Point> {
        self.state.viewport_ext
    }

    pub fn offset_window_org(&mut self, delta: Point) {
        self.state.window_org.x += delta.x;
        self.state.window_org.y += delta.y;
    }

    pub fn offset_viewport_org(&mut self, delta: Point) {
        self.state.viewport_org.x += delta.x;
        self.state.viewport_org.y += delta.y;
    }

    pub fn scale_window_ext(&mut self, x: (f64, f64), y: (f64, f64)) {
        if let Some(extent) = self.state.window_ext.as_mut()
            && x.1 != 0.0
            && y.1 != 0.0
        {
            extent.x = extent.x * x.0 / x.1;
            extent.y = extent.y * y.0 / y.1;
        }
    }

    pub fn scale_viewport_ext(&mut self, x: (f64, f64), y: (f64, f64)) {
        if let Some(extent) = self.state.viewport_ext.as_mut()
            && x.1 != 0.0
            && y.1 != 0.0
        {
            extent.x = extent.x * x.0 / x.1;
            extent.y = extent.y * y.0 / y.1;
        }
    }

    pub fn set_world(&mut self, matrix: Matrix) {
        self.state.world = matrix;
    }

    pub fn modify_world(&mut self, matrix: Matrix, mode: WorldMode) {
        self.state.world = match mode {
            WorldMode::Identity => Matrix::IDENTITY,
            WorldMode::Left => matrix.then(self.state.world),
            WorldMode::Right => self.state.world.then(matrix),
            WorldMode::Set => matrix,
        };
    }

    pub fn set_fill_mode(&mut self, code: u32) {
        self.state.rule = if code == ALTERNATE {
            FillRule::EvenOdd
        } else {
            FillRule::NonZero
        };
    }

    pub fn set_text_color(&mut self, color: Rgb) {
        self.state.text_color = color;
    }

    pub fn set_text_align(&mut self, align: u32) {
        self.state.text_align = align;
    }

    pub fn set_arc_direction(&mut self, clockwise: bool) {
        self.state.clockwise = clockwise;
    }

    pub fn save(&mut self) {
        if self.saved.len() < MAX_SAVED_STATES {
            self.saved.push(self.state.clone());
        }
    }

    pub fn restore(&mut self, relative: i32) {
        let depth = usize::try_from(relative.unsigned_abs()).unwrap_or(usize::MAX);
        let index = if relative < 0 {
            self.saved.len().checked_sub(depth)
        } else {
            depth.checked_sub(1)
        };
        if let Some(index) = index.filter(|index| *index < self.saved.len()) {
            self.saved.truncate(index + 1);
            if let Some(state) = self.saved.pop() {
                self.state = state;
            }
        }
    }

    pub fn insert(&mut self, index: usize, object: Object) -> Result<(), BoxError> {
        if index >= MAX_OBJECTS {
            return Err("the metafile has too many objects".into());
        }
        if self.objects.len() <= index {
            self.objects.resize(index + 1, None);
        }
        if let Some(slot) = self.objects.get_mut(index) {
            *slot = Some(object);
        }
        Ok(())
    }

    pub fn insert_free(&mut self, object: Object) -> Result<(), BoxError> {
        let index = self
            .objects
            .iter()
            .position(Option::is_none)
            .unwrap_or(self.objects.len());
        self.insert(index, object)
    }

    pub fn delete(&mut self, index: usize) {
        if let Some(slot) = self.objects.get_mut(index) {
            *slot = None;
        }
    }

    pub fn select(&mut self, index: u32) {
        let object = if index & STOCK_FLAG == 0 {
            usize::try_from(index)
                .ok()
                .and_then(|index| self.objects.get(index).cloned().flatten())
        } else {
            stock(index & !STOCK_FLAG)
        };
        match object {
            Some(Object::Pen(pen)) => self.state.pen = pen,
            Some(Object::Brush(brush)) => self.state.brush = brush,
            Some(Object::Font(font)) => self.state.font = font,
            Some(Object::Other) | None => {}
        }
    }

    fn style(&self, fill: bool, stroke: bool) -> Style {
        let pen = self.state.pen;
        let width = pen.width * self.transform().length_scale();
        Style {
            fill: self.state.brush.color.filter(|_| fill),
            rule: self.state.rule,
            stroke: (stroke && pen.visible).then_some(Stroke {
                color: pen.color,
                width: if width > 0.0 { width } else { 1.0 },
            }),
        }
    }

    fn emit(&mut self, logical: &Path, fill: bool, stroke: bool) -> Result<(), BoxError> {
        let device = logical.transform(self.transform());
        if let Some(recording) = self.recording.as_mut() {
            recording.append(&device);
            return Ok(());
        }
        let style = self.style(fill, stroke);
        self.canvas.draw(&device, &style)
    }

    pub fn flush(&mut self) -> Result<(), BoxError> {
        if self.open.is_empty() {
            return Ok(());
        }
        let open = mem::take(&mut self.open);
        let style = self.style(false, true);
        self.canvas.draw(&open, &style)
    }

    pub fn move_to(&mut self, point: Point) {
        self.state.position = point;
        let device = self.device(point);
        if let Some(recording) = self.recording.as_mut() {
            recording.move_to(device);
        }
    }

    fn continuation(&mut self) -> &mut Path {
        let start = self.device(self.state.position);
        let target = self.recording.as_mut().unwrap_or(&mut self.open);
        if target.current() != Some(start) {
            target.move_to(start);
        }
        target
    }

    pub fn line_to(&mut self, points: &[Point]) {
        let transform = self.transform();
        let target = self.continuation();
        for point in points {
            target.line_to(transform.apply(*point));
        }
        if let Some(last) = points.last() {
            self.state.position = *last;
        }
    }

    pub fn bezier_to(&mut self, points: &[Point]) {
        let transform = self.transform();
        let target = self.continuation();
        for [first, second, end] in points.as_chunks::<3>().0 {
            target.cubic_to(
                transform.apply(*first),
                transform.apply(*second),
                transform.apply(*end),
            );
        }
        if let Some([.., end]) = points.as_chunks::<3>().0.iter().last() {
            self.state.position = *end;
        }
    }

    pub fn poly_draw(&mut self, points: &[Point], kinds: &[u8]) {
        let mut pending: Vec<Point> = Vec::new();
        points.iter().zip(kinds).for_each(|(point, kind)| {
            match kind & 0x06 {
                0x06 => self.move_to(*point),
                0x02 => self.line_to(&[*point]),
                _ => {
                    pending.push(*point);
                    if pending.len() == 3 {
                        self.bezier_to(&pending);
                        pending.clear();
                    }
                }
            }
            if kind & 0x01 != 0 {
                self.close_figure();
            }
        });
    }

    pub fn polyline(&mut self, points: &[Point]) -> Result<(), BoxError> {
        self.emit(&Path::polyline(points.iter().copied(), false), false, true)
    }

    pub fn polygons(&mut self, polygons: &[Vec<Point>]) -> Result<(), BoxError> {
        let mut path = Path::new();
        for polygon in polygons {
            path.append(&Path::polyline(polygon.iter().copied(), true));
        }
        self.emit(&path, true, true)
    }

    pub fn bezier(&mut self, points: &[Point]) -> Result<(), BoxError> {
        let Some((start, rest)) = points.split_first() else {
            return Ok(());
        };
        let mut path = Path::new();
        path.move_to(*start);
        for [first, second, end] in rest.as_chunks::<3>().0 {
            path.cubic_to(*first, *second, *end);
        }
        self.emit(&path, false, true)
    }

    pub fn rectangle(&mut self, first: Point, second: Point) -> Result<(), BoxError> {
        self.emit(&Path::rect(first, second), true, true)
    }

    pub fn round_rect(
        &mut self,
        first: Point,
        second: Point,
        corner: Point,
    ) -> Result<(), BoxError> {
        let radii = Point::new(corner.x / 2.0, corner.y / 2.0);
        self.emit(&Path::rounded_rect(first, second, radii), true, true)
    }

    pub fn ellipse(&mut self, first: Point, second: Point) -> Result<(), BoxError> {
        let center = Point::new(
            f64::midpoint(first.x, second.x),
            f64::midpoint(first.y, second.y),
        );
        let radii = Point::new(
            (second.x - first.x).abs() / 2.0,
            (second.y - first.y).abs() / 2.0,
        );
        self.emit(&Path::ellipse(center, radii), true, true)
    }

    pub fn arc(
        &mut self,
        bounds: (Point, Point),
        ends: (Point, Point),
        kind: ArcKind,
    ) -> Result<(), BoxError> {
        let (first, second) = bounds;
        let center = Point::new(
            f64::midpoint(first.x, second.x),
            f64::midpoint(first.y, second.y),
        );
        let radii = Point::new(
            (second.x - first.x).abs() / 2.0,
            (second.y - first.y).abs() / 2.0,
        );
        let start = parametric(center, radii, ends.0);
        let mut sweep = parametric(center, radii, ends.1) - start;
        if self.state.clockwise {
            if sweep <= 0.0 {
                sweep += TAU;
            }
        } else if sweep >= 0.0 {
            sweep -= TAU;
        }
        let arc = Arc {
            center,
            radii,
            start,
            sweep,
        };
        if kind == ArcKind::ArcTo {
            self.line_to(&[arc.point(start)]);
            let transformed = self.transform();
            let target = self.continuation();
            let mut piece = Path::new();
            piece.arc(arc);
            target.append(&piece.transform(transformed));
            self.state.position = arc.point(start + sweep);
            return Ok(());
        }
        let mut path = Path::new();
        path.arc(arc);
        match kind {
            ArcKind::Pie => {
                path.line_to(center);
                path.close();
            }
            ArcKind::Chord => path.close(),
            ArcKind::Arc | ArcKind::ArcTo => {}
        }
        self.emit(&path, kind != ArcKind::Arc, true)
    }

    pub fn fill_rect(&mut self, first: Point, second: Point) -> Result<(), BoxError> {
        self.emit(&Path::rect(first, second), true, false)
    }

    pub fn begin_path(&mut self) {
        self.recording = Some(Path::new());
        self.finished = None;
    }

    pub fn end_path(&mut self) {
        self.finished = self.recording.take();
    }

    pub fn abort_path(&mut self) {
        self.recording = None;
        self.finished = None;
    }

    pub fn close_figure(&mut self) {
        if let Some(recording) = self.recording.as_mut() {
            recording.close();
        } else {
            self.open.close();
        }
    }

    pub fn paint_path(&mut self, fill: bool, stroke: bool) -> Result<(), BoxError> {
        let Some(path) = self.finished.take() else {
            return Ok(());
        };
        let style = self.style(fill, stroke);
        self.canvas.draw(&path, &style)
    }

    pub fn text(&mut self, at: Point, content: &str) -> Result<(), BoxError> {
        let align = self.state.text_align;
        let origin = if align & TA_UPDATECP == 0 {
            at
        } else {
            self.state.position
        };
        let transform = self.transform();
        let font = &self.state.font;
        let size = font.height.abs() * transform.apply_vector(Point::new(0.0, 1.0)).y.abs();
        let size = if size > 0.0 {
            size
        } else {
            DEFAULT_FONT_HEIGHT
        };
        let shift = match align & TA_BASELINE {
            TA_BASELINE => 0.0,
            TA_BOTTOM => -size * DESCENT,
            _ => size * ASCENT,
        };
        let anchor = match align & TA_CENTER {
            TA_CENTER => Anchor::Middle,
            TA_RIGHT => Anchor::End,
            _ => Anchor::Start,
        };
        let device = transform.apply(origin);
        let placement = Matrix::translate(0.0, shift)
            .then(Matrix::rotate(-font.escapement.to_radians() / 10.0))
            .then(Matrix::translate(device.x, device.y));
        self.canvas.text(&Text {
            content,
            placement,
            size,
            color: self.state.text_color,
            font: Some(&font.face),
            anchor,
            bold: font.weight >= BOLD_WEIGHT,
            italic: font.italic,
        })
    }

    pub fn image(&mut self, dib: &[u8], origin: Point, extent: Point) -> Result<(), BoxError> {
        let Ok(picture) = dib_picture(dib) else {
            return Ok(());
        };
        let placement = Matrix::scale(
            extent.x / picture.size.x.max(1.0),
            extent.y / picture.size.y.max(1.0),
        )
        .then(Matrix::translate(origin.x, origin.y))
        .then(self.transform());
        self.canvas.image(&picture.href, placement, picture.size)
    }

    pub fn finish(mut self, frame: Option<Rect>) -> Result<Vec<u8>, BoxError> {
        self.flush()?;
        self.canvas.finish(frame)
    }
}
