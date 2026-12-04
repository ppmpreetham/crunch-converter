mod literal;
pub mod sk;
pub mod sk1;

use std::f64::consts::TAU;
use std::mem;

use crunch_core::BoxError;

use crate::config::MAX_RECORDS;
use crate::geometry::{Arc, FillRule, Matrix, Path, Point};
use crate::svg::{Anchor, Canvas, Rect, Rgb, Stroke, Style, Text, font_style};
use literal::{Call, Literal};

const DEFAULT_LINE_WIDTH: f64 = 0.28;
const DEFAULT_FONT_SIZE: f64 = 12.0;
const A4: (f64, f64) = (595.276, 841.89);
const PAGE_FORMATS: [(&str, (f64, f64)); 8] = [
    ("A3", (841.89, 1190.551)),
    ("A4", A4),
    ("A5", (419.528, 595.276)),
    ("A6", (297.638, 419.528)),
    ("B5", (498.898, 708.661)),
    ("Letter", (612.0, 792.0)),
    ("Legal", (612.0, 1008.0)),
    ("Executive", (522.0, 756.0)),
];
const ARC_OPEN: f64 = 0.0;
const ARC_CHORD: f64 = 1.0;
const ARC_PIE: f64 = 2.0;
const LANDSCAPE: f64 = 1.0;

pub trait Dialect {
    const MAGIC: &'static str;
    fn color(value: &Literal) -> Option<Rgb>;
    fn text(value: &Literal, lines: &mut dyn Iterator<Item = &str>) -> String;
}

#[derive(Clone)]
struct Properties {
    fill: Option<Rgb>,
    line: Option<Rgb>,
    width: f64,
    font: String,
    size: f64,
}

struct Curve {
    path: Path,
    properties: Properties,
    fresh: bool,
    closed: bool,
}

struct Reader {
    canvas: Canvas,
    style: Properties,
    page: Option<(f64, f64)>,
    device: Matrix,
    visible: bool,
    curve: Option<Curve>,
}

impl Default for Properties {
    fn default() -> Self {
        Self {
            fill: None,
            line: Some(Rgb::BLACK),
            width: DEFAULT_LINE_WIDTH,
            font: "Times-Roman".to_owned(),
            size: DEFAULT_FONT_SIZE,
        }
    }
}

fn trafo(args: &[Literal]) -> Option<Matrix> {
    let numbers = args
        .iter()
        .map(Literal::number)
        .collect::<Option<Vec<f64>>>()?;
    match numbers.as_slice() {
        [x, y] => Some(Matrix::translate(*x, *y)),
        values => Matrix::from_slice(values.get(..6)?),
    }
}

pub fn render<D: Dialect>(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let text = String::from_utf8_lossy(input);
    let mut lines = text.lines();
    if !lines
        .next()
        .is_some_and(|header| header.starts_with(D::MAGIC))
    {
        return Err("the file does not start with the expected Sketch header".into());
    }
    let mut reader = Reader {
        canvas: Canvas::new(),
        style: Properties::default(),
        page: None,
        device: Matrix::scale(1.0, -1.0),
        visible: true,
        curve: None,
    };
    for _ in 0..MAX_RECORDS {
        let Some(line) = lines.next() else {
            break;
        };
        if let Some(call) = literal::call(line.trim()) {
            reader.apply::<D>(&call, &mut lines)?;
        }
    }
    reader.flush()?;
    let frame = reader
        .page
        .map(|(width, height)| Rect::spanning(Point::default(), Point::new(width, height)));
    reader.canvas.finish(frame)
}

impl Reader {
    fn apply<D: Dialect>(
        &mut self,
        call: &Call,
        lines: &mut dyn Iterator<Item = &str>,
    ) -> Result<(), BoxError> {
        if !matches!(call.name.as_str(), "bs" | "bc" | "bn" | "bC") {
            self.flush()?;
        }
        let args = call.args.as_slice();
        let first = args.first();
        match call.name.as_str() {
            "layout" => self.layout(args),
            "layer" => {
                self.visible = args
                    .get(1)
                    .and_then(Literal::number)
                    .is_none_or(|flag| flag != 0.0);
            }
            "guidelayer" | "grid" | "masterlayer" => self.visible = false,
            "fp" => self.style.fill = first.and_then(D::color),
            "fe" => self.style.fill = None,
            "lp" => self.style.line = first.and_then(D::color),
            "le" => self.style.line = None,
            "lw" => {
                self.style.width = first
                    .and_then(Literal::number)
                    .unwrap_or(DEFAULT_LINE_WIDTH);
            }
            "Fn" => first
                .and_then(Literal::text)
                .unwrap_or_default()
                .clone_into(&mut self.style.font),
            "Fs" => {
                self.style.size = first.and_then(Literal::number).unwrap_or(DEFAULT_FONT_SIZE);
            }
            "r" => self.rectangle(args)?,
            "e" => self.ellipse(args)?,
            "b" => {
                self.curve = Some(Curve {
                    path: Path::new(),
                    properties: mem::take(&mut self.style),
                    fresh: true,
                    closed: false,
                });
            }
            "bs" | "bc" | "bn" | "bC" => self.segment(&call.name, args),
            "txt" => {
                let content = first.map(|value| D::text(value, lines)).unwrap_or_default();
                self.text(&content, args.get(1))?;
            }
            _ => {}
        }
        Ok(())
    }

    fn layout(&mut self, args: &[Literal]) {
        let (size, orientation) = match args {
            [Literal::List(size), orientation, ..] | [_, Literal::List(size), orientation] => {
                let size = match size.as_slice() {
                    [width, height] => width.number().zip(height.number()),
                    _ => None,
                };
                (size, orientation.number())
            }
            [name, orientation, ..] => (
                PAGE_FORMATS
                    .iter()
                    .find(|(format, _)| name.text() == Some(format))
                    .map_or(Some(A4), |(_, size)| Some(*size)),
                orientation.number(),
            ),
            _ => (None, None),
        };
        self.page = size.map(|(width, height)| {
            if orientation == Some(LANDSCAPE) {
                (height, width)
            } else {
                (width, height)
            }
        });
        let height = self.page.map_or(0.0, |(_, height)| height);
        self.device = Matrix::new(1.0, 0.0, 0.0, -1.0, 0.0, height);
    }

    fn draw(&mut self, path: &Path, properties: &Properties, closed: bool) -> Result<(), BoxError> {
        if !self.visible {
            return Ok(());
        }
        let style = Style {
            fill: properties.fill.filter(|_| closed),
            rule: FillRule::EvenOdd,
            stroke: properties.line.map(|color| Stroke {
                color,
                width: properties.width.max(0.0),
            }),
        };
        self.canvas.draw(&path.transform(self.device), &style)
    }

    fn rectangle(&mut self, args: &[Literal]) -> Result<(), BoxError> {
        let properties = mem::take(&mut self.style);
        let Some(matrix) = trafo(args) else {
            return Ok(());
        };
        let radius = |index: usize| args.get(index).and_then(Literal::number).unwrap_or(0.0);
        let unit = Path::rounded_rect(
            Point::default(),
            Point::new(1.0, 1.0),
            Point::new(radius(6), radius(7)),
        );
        self.draw(&unit.transform(matrix), &properties, true)
    }

    fn ellipse(&mut self, args: &[Literal]) -> Result<(), BoxError> {
        let properties = mem::take(&mut self.style);
        let Some(matrix) = trafo(args) else {
            return Ok(());
        };
        let value = |index: usize, default: f64| {
            args.get(index).and_then(Literal::number).unwrap_or(default)
        };
        let (start, end, kind) = (value(6, 0.0), value(7, 0.0), value(8, ARC_PIE));
        let center = Point::default();
        let radii = Point::new(1.0, 1.0);
        if (start - end).abs() < f64::EPSILON {
            let path = Path::ellipse(center, radii).transform(matrix);
            return self.draw(&path, &properties, true);
        }
        let mut path = Path::new();
        path.arc(Arc {
            center,
            radii,
            start,
            sweep: (end - start).rem_euclid(TAU),
        });
        if kind != ARC_OPEN {
            if kind != ARC_CHORD {
                path.line_to(center);
            }
            path.close();
        }
        self.draw(&path.transform(matrix), &properties, kind != ARC_OPEN)
    }

    fn segment(&mut self, name: &str, args: &[Literal]) {
        let Some(curve) = self.curve.as_mut() else {
            return;
        };
        let numbers: Vec<f64> = args.iter().filter_map(Literal::number).collect();
        match (name, numbers.as_slice()) {
            ("bs" | "bc", [x, y, ..]) if curve.fresh => {
                curve.path.move_to(Point::new(*x, *y));
                curve.fresh = false;
            }
            ("bs", [x, y, ..]) => curve.path.line_to(Point::new(*x, *y)),
            ("bc", [x1, y1, x2, y2, x3, y3, ..]) => curve.path.cubic_to(
                Point::new(*x1, *y1),
                Point::new(*x2, *y2),
                Point::new(*x3, *y3),
            ),
            ("bn", _) => curve.fresh = true,
            ("bC", _) => {
                curve.path.close();
                curve.closed = true;
            }
            _ => {}
        }
    }

    fn flush(&mut self) -> Result<(), BoxError> {
        if let Some(curve) = self.curve.take() {
            self.draw(&curve.path, &curve.properties, curve.closed)?;
        }
        Ok(())
    }

    fn text(&mut self, content: &str, placement: Option<&Literal>) -> Result<(), BoxError> {
        let properties = mem::take(&mut self.style);
        let matrix = placement.and_then(|value| match value {
            Literal::List(values) => trafo(values),
            _ => None,
        });
        let Some(matrix) = matrix.filter(|_| self.visible) else {
            return Ok(());
        };
        let (family, bold, italic) = font_style(&properties.font);
        self.canvas.text(&Text {
            content,
            placement: Matrix::scale(1.0, -1.0).then(matrix).then(self.device),
            size: properties.size,
            color: properties.fill.unwrap_or(Rgb::BLACK),
            font: Some(&family),
            anchor: Anchor::Start,
            bold,
            italic,
        })
    }
}
