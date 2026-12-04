use std::f64::consts::PI;
use std::mem;

use crunch_core::BoxError;

use super::op::{MatrixOp, PaintOp, PathOp, StateOp};
use super::runtime::Core;
use super::value::{Fault, Outcome, Span, Value};
use crate::config::MAX_SAVED_STATES;
use crate::geometry::{Arc, FillRule, Matrix, Path, Point};
use crate::svg::{Canvas, Rect, Rgb, Stroke, Style};

const HAIRLINE: f64 = 0.5;

#[derive(Clone)]
pub struct GState {
    pub ctm: Matrix,
    pub color: Rgb,
    pub line_width: f64,
    pub path: Path,
    pub font: Option<usize>,
    pub components: usize,
}

pub struct Graphics {
    pub state: GState,
    saved: Vec<GState>,
    pub canvas: Canvas,
    pub default: Matrix,
}

impl Graphics {
    pub fn new(device: Matrix) -> Self {
        Self {
            state: GState {
                ctm: device,
                color: Rgb::BLACK,
                line_width: 1.0,
                path: Path::new(),
                font: None,
                components: 1,
            },
            saved: Vec::new(),
            canvas: Canvas::new(),
            default: device,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.canvas.is_empty()
    }

    pub fn finish(self, view: Option<Rect>) -> Result<Vec<u8>, BoxError> {
        self.canvas.finish(view)
    }

    fn device(&self, x: f64, y: f64) -> Point {
        self.state.ctm.apply(Point::new(x, y))
    }

    fn relative(&self, dx: f64, dy: f64) -> Outcome<Point> {
        let current = self
            .state
            .path
            .current()
            .ok_or(Fault::Unsupported("nocurrentpoint"))?;
        let delta = self.state.ctm.apply_vector(Point::new(dx, dy));
        Ok(Point::new(current.x + delta.x, current.y + delta.y))
    }

    fn user(&self, point: Point) -> Outcome<Point> {
        Ok(self.state.ctm.inverse().ok_or(Fault::Range)?.apply(point))
    }

    fn draw_path(&mut self, fill: Option<FillRule>, stroke: bool) -> Result<(), Fault> {
        let path = mem::take(&mut self.state.path);
        let width = self.state.line_width * self.state.ctm.length_scale();
        let style = Style {
            fill: fill.map(|_| self.state.color),
            rule: fill.unwrap_or_default(),
            stroke: stroke.then_some(Stroke {
                color: self.state.color,
                width: if width > 0.0 { width } else { HAIRLINE },
            }),
        };
        self.canvas.draw(&path, &style).map_err(|_| Fault::Limit)
    }
}

fn hsb(hue: f64, saturation: f64, brightness: f64) -> Rgb {
    let sector = (hue.clamp(0.0, 1.0) * 6.0) % 6.0;
    let fraction = sector - sector.floor();
    let (p, q, t) = (
        brightness * (1.0 - saturation),
        brightness * (1.0 - saturation * fraction),
        brightness * (1.0 - saturation * (1.0 - fraction)),
    );
    let (red, green, blue) = match sector.floor() {
        value if value < 1.0 => (brightness, t, p),
        value if value < 2.0 => (q, brightness, p),
        value if value < 3.0 => (p, brightness, t),
        value if value < 4.0 => (p, q, brightness),
        value if value < 5.0 => (t, p, brightness),
        _ => (brightness, p, q),
    };
    Rgb::from_unit(red, green, blue)
}

impl Graphics {
    pub fn state(&mut self, core: &mut Core<'_>, op: StateOp) -> Outcome<()> {
        match op {
            StateOp::Gsave | StateOp::Save => {
                if self.saved.len() >= MAX_SAVED_STATES {
                    return Err(Fault::Limit);
                }
                self.saved.push(self.state.clone());
                if op == StateOp::Save {
                    return core.push(Value::Save);
                }
            }
            StateOp::Grestore | StateOp::Restore => {
                if let Some(state) = self.saved.pop() {
                    self.state = state;
                }
                if op == StateOp::Restore {
                    core.pop()?;
                }
            }
            StateOp::GrestoreAll => {
                if let Some(state) = self.saved.first().cloned() {
                    self.state = state;
                    self.saved.clear();
                }
            }
            StateOp::InitGraphics => {
                self.state = Self::new(self.default).state;
            }
            StateOp::SetLineWidth => {
                let width = core.pop_number()?.abs();
                self.state.line_width = width;
            }
            StateOp::CurrentLineWidth => {
                let width = self.state.line_width;
                return core.push(Value::Real(width));
            }
            StateOp::CurrentPoint => {
                let current = self
                    .state
                    .path
                    .current()
                    .ok_or(Fault::Unsupported("nocurrentpoint"))?;
                let point = self.user(current)?;
                core.push(Value::Real(point.x))?;
                return core.push(Value::Real(point.y));
            }
            _ => return self.color(core, op),
        }
        Ok(())
    }

    fn color(&mut self, core: &mut Core<'_>, op: StateOp) -> Outcome<()> {
        let color = match op {
            StateOp::SetGray => Rgb::gray(core.pop_number()?),
            StateOp::SetRgbColor | StateOp::SetHsbColor => {
                let third = core.pop_number()?;
                let second = core.pop_number()?;
                let first = core.pop_number()?;
                if op == StateOp::SetRgbColor {
                    Rgb::from_unit(first, second, third)
                } else {
                    hsb(first, second, third)
                }
            }
            StateOp::SetCmykColor => Self::cmyk(core)?,
            StateOp::SetColor => match self.state.components {
                3 => return self.color(core, StateOp::SetRgbColor),
                4 => Self::cmyk(core)?,
                _ => Rgb::gray(core.pop_number().unwrap_or(0.0)),
            },
            StateOp::SetColorSpace => {
                self.state.components = core.pop_color_space()?;
                return Ok(());
            }
            StateOp::CurrentGray => {
                let color = self.state.color;
                let gray =
                    (f64::from(color.red) + f64::from(color.green) + f64::from(color.blue)) / 765.0;
                return core.push(Value::Real(gray));
            }
            _ => {
                let color = self.state.color;
                for channel in [color.red, color.green, color.blue] {
                    core.push(Value::Real(f64::from(channel) / 255.0))?;
                }
                return Ok(());
            }
        };
        self.state.color = color;
        Ok(())
    }

    fn cmyk(core: &mut Core<'_>) -> Outcome<Rgb> {
        let black = core.pop_number()?;
        let yellow = core.pop_number()?;
        let magenta = core.pop_number()?;
        let cyan = core.pop_number()?;
        Ok(Rgb::cmyk(cyan, magenta, yellow, black))
    }

    pub fn matrix(&mut self, core: &mut Core<'_>, op: MatrixOp) -> Outcome<()> {
        let target = if matches!(
            op,
            MatrixOp::Matrix | MatrixOp::Concat | MatrixOp::SetMatrix
        ) {
            None
        } else {
            core.pop_matrix_target()
        };
        let ctm = self.state.ctm;
        let built = match op {
            MatrixOp::Translate => {
                let (x, y) = core.pop_point()?;
                Matrix::translate(x, y)
            }
            MatrixOp::Scale => {
                let (x, y) = core.pop_point()?;
                Matrix::scale(x, y)
            }
            MatrixOp::Rotate => Matrix::rotate(core.pop_number()?.to_radians()),
            _ => return self.matrix_query(core, op, target, ctm),
        };
        if let Some(span) = target {
            core.write_matrix(span, built)
        } else {
            self.state.ctm = built.then(ctm);
            Ok(())
        }
    }

    fn matrix_query(
        &mut self,
        core: &mut Core<'_>,
        op: MatrixOp,
        target: Option<Span>,
        ctm: Matrix,
    ) -> Outcome<()> {
        match op {
            MatrixOp::Concat => {
                let matrix = core.pop()?.array()?;
                self.state.ctm = core.read_matrix(matrix)?.then(ctm);
                Ok(())
            }
            MatrixOp::Matrix => core.new_matrix(Matrix::IDENTITY),
            MatrixOp::SetMatrix => {
                let matrix = core.pop()?.array()?;
                self.state.ctm = core.read_matrix(matrix)?;
                Ok(())
            }
            MatrixOp::CurrentMatrix | MatrixOp::DefaultMatrix | MatrixOp::IdentMatrix => {
                let span = target.ok_or(Fault::Type)?;
                let value = match op {
                    MatrixOp::CurrentMatrix => ctm,
                    MatrixOp::DefaultMatrix => self.default,
                    _ => Matrix::IDENTITY,
                };
                core.write_matrix(span, value)
            }
            MatrixOp::ConcatMatrix => {
                let second = core.pop()?.array()?;
                let first = core.pop()?.array()?;
                let product = core.read_matrix(first)?.then(core.read_matrix(second)?);
                core.write_matrix(target.ok_or(Fault::Type)?, product)
            }
            MatrixOp::InvertMatrix => {
                let source = core.pop()?.array()?;
                let inverse = core.read_matrix(source)?.inverse().ok_or(Fault::Range)?;
                core.write_matrix(target.ok_or(Fault::Type)?, inverse)
            }
            _ => Self::transform_point(core, op, target, ctm),
        }
    }

    fn transform_point(
        core: &mut Core<'_>,
        op: MatrixOp,
        target: Option<Span>,
        ctm: Matrix,
    ) -> Outcome<()> {
        let matrix = match target {
            Some(span) => core.read_matrix(span)?,
            None => ctm,
        };
        let (x, y) = core.pop_point()?;
        let point = Point::new(x, y);
        let result = match op {
            MatrixOp::Transform => matrix.apply(point),
            MatrixOp::DTransform => matrix.apply_vector(point),
            MatrixOp::ITransform => matrix.inverse().ok_or(Fault::Range)?.apply(point),
            _ => matrix.inverse().ok_or(Fault::Range)?.apply_vector(point),
        };
        core.push(Value::Real(result.x))?;
        core.push(Value::Real(result.y))
    }

    pub fn path(&mut self, core: &mut Core<'_>, op: PathOp) -> Outcome<()> {
        match op {
            PathOp::NewPath => self.state.path = Path::new(),
            PathOp::MoveTo | PathOp::LineTo => {
                let (x, y) = core.pop_point()?;
                let point = self.device(x, y);
                let path = &mut self.state.path;
                if op == PathOp::MoveTo {
                    path.move_to(point);
                } else {
                    path.current().ok_or(Fault::Unsupported("nocurrentpoint"))?;
                    path.line_to(point);
                }
            }
            PathOp::RMoveTo | PathOp::RLineTo => {
                let (x, y) = core.pop_point()?;
                let point = self.relative(x, y)?;
                let path = &mut self.state.path;
                if op == PathOp::RMoveTo {
                    path.move_to(point);
                } else {
                    path.line_to(point);
                }
            }
            PathOp::CurveTo | PathOp::RCurveTo => self.curve(core, op == PathOp::RCurveTo)?,
            PathOp::Arc | PathOp::ArcN => self.arc(core, op == PathOp::ArcN)?,
            PathOp::ArcT | PathOp::ArcTo => self.arc_to(core, op == PathOp::ArcTo)?,
            PathOp::ClosePath => self.state.path.close(),
            PathOp::PathBBox => return self.path_bbox(core),
        }
        Ok(())
    }

    fn curve(&mut self, core: &mut Core<'_>, relative: bool) -> Outcome<()> {
        let (x3, y3) = core.pop_point()?;
        let (x2, y2) = core.pop_point()?;
        let (x1, y1) = core.pop_point()?;
        let points = if relative {
            [
                self.relative(x1, y1)?,
                self.relative(x2, y2)?,
                self.relative(x3, y3)?,
            ]
        } else {
            [
                self.device(x1, y1),
                self.device(x2, y2),
                self.device(x3, y3),
            ]
        };
        self.state
            .path
            .current()
            .ok_or(Fault::Unsupported("nocurrentpoint"))?;
        let [first, second, end] = points;
        self.state.path.cubic_to(first, second, end);
        Ok(())
    }

    fn arc(&mut self, core: &mut Core<'_>, negative: bool) -> Outcome<()> {
        let end = core.pop_number()?;
        let mut start = core.pop_number()?;
        let radius = core.pop_number()?;
        let (x, y) = core.pop_point()?;
        let mut stop = end;
        if negative {
            while stop > start {
                stop -= 360.0;
            }
        } else {
            while stop < start {
                stop += 360.0;
            }
        }
        if (stop - start).abs() > 720.0 {
            start = stop - 360.0_f64.copysign(stop - start);
        }
        let mut piece = Path::new();
        piece.arc(Arc {
            center: Point::new(x, y),
            radii: Point::new(radius, radius),
            start: start.to_radians(),
            sweep: (stop - start).to_radians(),
        });
        let device = piece.transform(self.state.ctm);
        self.state.path.connect(&device);
        Ok(())
    }

    fn arc_to(&mut self, core: &mut Core<'_>, push: bool) -> Outcome<()> {
        let radius = core.pop_number()?;
        let (x2, y2) = core.pop_point()?;
        let (x1, y1) = core.pop_point()?;
        let current = self
            .state
            .path
            .current()
            .ok_or(Fault::Unsupported("nocurrentpoint"))?;
        let start = self.user(current)?;
        let corner = Point::new(x1, y1);
        let unit = |to: Point| {
            let (dx, dy) = (to.x - corner.x, to.y - corner.y);
            let length = dx.hypot(dy).max(f64::EPSILON);
            Point::new(dx / length, dy / length)
        };
        let (first, second) = (unit(start), unit(Point::new(x2, y2)));
        let angle = (first.x * second.x + first.y * second.y)
            .clamp(-1.0, 1.0)
            .acos();
        let distance = radius / (angle / 2.0).tan().max(f64::EPSILON);
        let tangent = |direction: Point| {
            Point::new(
                corner.x + direction.x * distance,
                corner.y + direction.y * distance,
            )
        };
        let (t1, t2) = (tangent(first), tangent(second));
        let mut piece = Path::new();
        piece.move_to(t1);
        if angle > f64::EPSILON && angle < PI - f64::EPSILON {
            let bisector = Point::new(first.x + second.x, first.y + second.y);
            let length = bisector.x.hypot(bisector.y).max(f64::EPSILON);
            let offset = radius / (angle / 2.0).sin();
            let center = Point::new(
                corner.x + bisector.x / length * offset,
                corner.y + bisector.y / length * offset,
            );
            let from = (t1.y - center.y).atan2(t1.x - center.x);
            let mut sweep = (t2.y - center.y).atan2(t2.x - center.x) - from;
            if sweep > PI {
                sweep -= 2.0 * PI;
            } else if sweep < -PI {
                sweep += 2.0 * PI;
            }
            piece.arc(Arc {
                center,
                radii: Point::new(radius, radius),
                start: from,
                sweep,
            });
        }
        let device = piece.transform(self.state.ctm);
        self.state.path.connect(&device);
        if push {
            [t1.x, t1.y, t2.x, t2.y]
                .into_iter()
                .try_for_each(|value| core.push(Value::Real(value)))?;
        }
        Ok(())
    }

    fn path_bbox(&self, core: &mut Core<'_>) -> Outcome<()> {
        let inverse = self.state.ctm.inverse().ok_or(Fault::Range)?;
        let bounds = self
            .state
            .path
            .points()
            .map(|point| inverse.apply(point))
            .fold(Rect::EMPTY, Rect::include);
        if !bounds.is_valid() {
            return Err(Fault::Unsupported("nocurrentpoint"));
        }
        [bounds.left, bounds.top, bounds.right, bounds.bottom]
            .into_iter()
            .try_for_each(|value| core.push(Value::Real(value)))
    }

    pub fn paint(&mut self, core: &mut Core<'_>, op: PaintOp) -> Outcome<()> {
        match op {
            PaintOp::Fill => self.draw_path(Some(FillRule::NonZero), false),
            PaintOp::EoFill => self.draw_path(Some(FillRule::EvenOdd), false),
            PaintOp::Stroke => self.draw_path(None, true),
            PaintOp::RectFill | PaintOp::RectStroke => {
                let height = core.pop_number()?;
                let width = core.pop_number()?;
                let (x, y) = core.pop_point()?;
                let saved = mem::replace(
                    &mut self.state.path,
                    Path::rect(Point::new(x, y), Point::new(x + width, y + height))
                        .transform(self.state.ctm),
                );
                let result = if op == PaintOp::RectFill {
                    self.draw_path(Some(FillRule::NonZero), false)
                } else {
                    self.draw_path(None, true)
                };
                self.state.path = saved;
                result
            }
            PaintOp::ShowPage | PaintOp::Image | PaintOp::ImageMask | PaintOp::ColorImage => Ok(()),
        }
    }
}
