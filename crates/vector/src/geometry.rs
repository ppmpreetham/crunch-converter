use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::fmt::{self, Display, Formatter, Write};
use std::str;

use crate::number::{Fine, Num};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

impl Default for Matrix {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Matrix {
    pub const IDENTITY: Self = Self::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

    pub const fn new(xx: f64, yx: f64, xy: f64, yy: f64, dx: f64, dy: f64) -> Self {
        Self {
            a: xx,
            b: yx,
            c: xy,
            d: yy,
            e: dx,
            f: dy,
        }
    }

    pub fn from_slice(values: &[f64]) -> Option<Self> {
        match *values {
            [xx, yx, xy, yy, dx, dy] => Some(Self::new(xx, yx, xy, yy, dx, dy)),
            _ => None,
        }
    }

    pub const fn translate(x: f64, y: f64) -> Self {
        Self::new(1.0, 0.0, 0.0, 1.0, x, y)
    }

    pub const fn scale(x: f64, y: f64) -> Self {
        Self::new(x, 0.0, 0.0, y, 0.0, 0.0)
    }

    pub fn rotate(radians: f64) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self::new(cos, sin, -sin, cos, 0.0, 0.0)
    }

    pub fn then(self, outer: Self) -> Self {
        Self::new(
            outer.a * self.a + outer.c * self.b,
            outer.b * self.a + outer.d * self.b,
            outer.a * self.c + outer.c * self.d,
            outer.b * self.c + outer.d * self.d,
            outer.a * self.e + outer.c * self.f + outer.e,
            outer.b * self.e + outer.d * self.f + outer.f,
        )
    }

    pub fn apply(self, point: Point) -> Point {
        Point::new(
            self.a * point.x + self.c * point.y + self.e,
            self.b * point.x + self.d * point.y + self.f,
        )
    }

    pub fn apply_vector(self, point: Point) -> Point {
        Point::new(
            self.a * point.x + self.c * point.y,
            self.b * point.x + self.d * point.y,
        )
    }

    pub fn length_scale(self) -> f64 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }

    pub fn inverse(self) -> Option<Self> {
        let determinant = self.a * self.d - self.b * self.c;
        (determinant.abs() > f64::EPSILON).then(|| {
            let (a, b, c, d) = (
                self.d / determinant,
                -self.b / determinant,
                -self.c / determinant,
                self.a / determinant,
            );
            Self::new(
                a,
                b,
                c,
                d,
                -(a * self.e + c * self.f),
                -(b * self.e + d * self.f),
            )
        })
    }
}

impl Display for Matrix {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "matrix({} {} {} {} {} {})",
            Fine(self.a),
            Fine(self.b),
            Fine(self.c),
            Fine(self.d),
            Fine(self.e),
            Fine(self.f)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Move(Point),
    Line(Point),
    Cubic(Point, Point, Point),
    Close,
}

#[derive(Clone, Debug, Default)]
pub struct Path {
    segments: Vec<Segment>,
    start: Option<Point>,
    current: Option<Point>,
}

#[derive(Clone, Copy)]
pub struct Arc {
    pub center: Point,
    pub radii: Point,
    pub start: f64,
    pub sweep: f64,
}

impl Arc {
    pub fn point(&self, angle: f64) -> Point {
        let (sin, cos) = angle.sin_cos();
        Point::new(
            self.center.x + self.radii.x * cos,
            self.center.y + self.radii.y * sin,
        )
    }

    pub fn through(start: Point, middle: Point, end: Point) -> Option<Self> {
        let determinant = 2.0
            * (start.x * (middle.y - end.y)
                + middle.x * (end.y - start.y)
                + end.x * (start.y - middle.y));
        if determinant.abs() < 1e-12 {
            return None;
        }
        let square = |point: Point| point.x * point.x + point.y * point.y;
        let center = Point::new(
            (square(start) * (middle.y - end.y)
                + square(middle) * (end.y - start.y)
                + square(end) * (start.y - middle.y))
                / determinant,
            (square(start) * (end.x - middle.x)
                + square(middle) * (start.x - end.x)
                + square(end) * (middle.x - start.x))
                / determinant,
        );
        let radius = (start.x - center.x).hypot(start.y - center.y);
        let angle = |point: Point| (point.y - center.y).atan2(point.x - center.x);
        let (from, through, to) = (angle(start), angle(middle), angle(end));
        let counter = (to - from).rem_euclid(TAU);
        let sweep = if (through - from).rem_euclid(TAU) <= counter {
            counter
        } else {
            counter - TAU
        };
        Some(Self {
            center,
            radii: Point::new(radius, radius),
            start: from,
            sweep,
        })
    }

    fn pieces(&self) -> [f64; 4] {
        let sweep = self.sweep.clamp(-TAU, TAU);
        let magnitude = sweep.abs();
        let count = if magnitude <= FRAC_PI_2 {
            1.0
        } else if magnitude <= PI {
            2.0
        } else if magnitude <= PI + FRAC_PI_2 {
            3.0
        } else {
            4.0
        };
        let step = sweep / count;
        [1.0, 2.0, 3.0, 4.0].map(|index| if index <= count { step } else { 0.0 })
    }
}

impl Path {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn polyline(points: impl IntoIterator<Item = Point>, closed: bool) -> Self {
        let mut path = Self::new();
        points.into_iter().for_each(|point| path.extend_to(point));
        if closed {
            path.close();
        }
        path
    }

    pub fn rect(first: Point, second: Point) -> Self {
        Self::polyline(
            [
                first,
                Point::new(second.x, first.y),
                second,
                Point::new(first.x, second.y),
            ],
            true,
        )
    }

    pub fn rounded_rect(first: Point, second: Point, radii: Point) -> Self {
        let (left, right) = (first.x.min(second.x), first.x.max(second.x));
        let (top, bottom) = (first.y.min(second.y), first.y.max(second.y));
        let rx = radii.x.abs().min((right - left) / 2.0);
        let ry = radii.y.abs().min((bottom - top) / 2.0);
        if rx <= 0.0 || ry <= 0.0 {
            return Self::rect(first, second);
        }
        let mut path = Self::new();
        let corners = [
            (Point::new(right - rx, top + ry), -FRAC_PI_2),
            (Point::new(right - rx, bottom - ry), 0.0),
            (Point::new(left + rx, bottom - ry), FRAC_PI_2),
            (Point::new(left + rx, top + ry), PI),
        ];
        for (center, start) in corners {
            path.arc(Arc {
                center,
                radii: Point::new(rx, ry),
                start,
                sweep: FRAC_PI_2,
            });
        }
        path.close();
        path
    }

    pub fn ellipse(center: Point, radii: Point) -> Self {
        let mut path = Self::new();
        path.arc(Arc {
            center,
            radii,
            start: 0.0,
            sweep: TAU,
        });
        path.close();
        path
    }

    pub fn move_to(&mut self, point: Point) {
        self.segments.push(Segment::Move(point));
        self.start = Some(point);
        self.current = Some(point);
    }

    pub fn line_to(&mut self, point: Point) {
        self.segments.push(Segment::Line(point));
        self.current = Some(point);
    }

    pub fn extend_to(&mut self, point: Point) {
        if self.current.is_some() {
            self.line_to(point);
        } else {
            self.move_to(point);
        }
    }

    pub fn cubic_to(&mut self, first: Point, second: Point, end: Point) {
        if self.current.is_none() {
            self.move_to(first);
        }
        self.segments.push(Segment::Cubic(first, second, end));
        self.current = Some(end);
    }

    pub fn close(&mut self) {
        if self.current.is_some() {
            self.segments.push(Segment::Close);
            self.current = self.start;
        }
    }

    pub fn current(&self) -> Option<Point> {
        self.current
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn has_closed_figure(&self) -> bool {
        self.segments.contains(&Segment::Close)
    }

    pub fn arc(&mut self, arc: Arc) {
        self.extend_to(arc.point(arc.start));
        arc.pieces()
            .into_iter()
            .filter(|step| *step != 0.0)
            .fold(arc.start, |angle, step| {
                let end = angle + step;
                let kappa = 4.0 / 3.0 * (step / 4.0).tan();
                let (from, to) = (arc.point(angle), arc.point(end));
                let tangent = |at: f64, point: Point, sign: f64| {
                    let (sin, cos) = at.sin_cos();
                    Point::new(
                        point.x - sign * kappa * arc.radii.x * sin,
                        point.y + sign * kappa * arc.radii.y * cos,
                    )
                };
                self.cubic_to(tangent(angle, from, 1.0), tangent(end, to, -1.0), to);
                end
            });
    }

    pub fn append(&mut self, other: &Self) {
        self.segments.extend_from_slice(&other.segments);
        if other.current.is_some() {
            self.start = other.start;
            self.current = other.current;
        }
    }

    pub fn arc_to(&mut self, radii: Point, rotation: f64, large: bool, sweep: bool, end: Point) {
        let Some(start) = self.current else {
            self.move_to(end);
            return;
        };
        let (rx, ry) = (radii.x.abs(), radii.y.abs());
        if rx <= f64::EPSILON || ry <= f64::EPSILON || start == end {
            self.line_to(end);
            return;
        }
        let (sin, cos) = rotation.sin_cos();
        let (dx, dy) = ((start.x - end.x) / 2.0, (start.y - end.y) / 2.0);
        let (x1, y1) = (cos * dx + sin * dy, -sin * dx + cos * dy);
        let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
        let (rx, ry) = if lambda > 1.0 {
            (rx * lambda.sqrt(), ry * lambda.sqrt())
        } else {
            (rx, ry)
        };
        let numerator = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
        let denominator = rx * rx * y1 * y1 + ry * ry * x1 * x1;
        let factor = (numerator / denominator.max(f64::EPSILON)).sqrt()
            * if large == sweep { -1.0 } else { 1.0 };
        let (cx1, cy1) = (factor * rx * y1 / ry, -factor * ry * x1 / rx);
        let angle = |ux: f64, uy: f64| uy.atan2(ux);
        let theta = angle((x1 - cx1) / rx, (y1 - cy1) / ry);
        let mut delta = angle((-x1 - cx1) / rx, (-y1 - cy1) / ry) - theta;
        if sweep && delta < 0.0 {
            delta += TAU;
        } else if !sweep && delta > 0.0 {
            delta -= TAU;
        }
        let mut piece = Self::new();
        piece.arc(Arc {
            center: Point::default(),
            radii: Point::new(rx, ry),
            start: theta,
            sweep: delta,
        });
        let placement = Matrix::new(
            cos,
            sin,
            -sin,
            cos,
            f64::midpoint(start.x, end.x) + cos * cx1 - sin * cy1,
            f64::midpoint(start.y, end.y) + sin * cx1 + cos * cy1,
        );
        self.connect(&piece.transform(placement));
    }

    pub fn connect(&mut self, other: &Self) {
        other.segments.iter().for_each(|segment| match *segment {
            Segment::Move(point) if self.current == Some(point) => {}
            Segment::Move(point) => self.extend_to(point),
            Segment::Line(point) => self.line_to(point),
            Segment::Cubic(first, second, end) => self.cubic_to(first, second, end),
            Segment::Close => self.close(),
        });
    }

    pub fn transform(&self, matrix: Matrix) -> Self {
        let map = |point: Point| matrix.apply(point);
        Self {
            segments: self
                .segments
                .iter()
                .map(|segment| match *segment {
                    Segment::Move(point) => Segment::Move(map(point)),
                    Segment::Line(point) => Segment::Line(map(point)),
                    Segment::Cubic(first, second, end) => {
                        Segment::Cubic(map(first), map(second), map(end))
                    }
                    Segment::Close => Segment::Close,
                })
                .collect(),
            start: self.start.map(map),
            current: self.current.map(map),
        }
    }

    pub fn points(&self) -> impl Iterator<Item = Point> + '_ {
        self.segments.iter().flat_map(|segment| match *segment {
            Segment::Move(point) | Segment::Line(point) => vec![point],
            Segment::Cubic(first, second, end) => vec![first, second, end],
            Segment::Close => Vec::new(),
        })
    }

    pub fn write_data(&self, out: &mut String) -> fmt::Result {
        self.segments.iter().try_for_each(|segment| match *segment {
            Segment::Move(point) => write!(out, "M{} {}", Num(point.x), Num(point.y)),
            Segment::Line(point) => write!(out, "L{} {}", Num(point.x), Num(point.y)),
            Segment::Cubic(first, second, end) => write!(
                out,
                "C{} {} {} {} {} {}",
                Num(first.x),
                Num(first.y),
                Num(second.x),
                Num(second.y),
                Num(end.x),
                Num(end.y)
            ),
            Segment::Close => out.write_char('Z'),
        })
    }
}

struct Tokens<'a> {
    bytes: &'a [u8],
    position: usize,
}

struct Builder {
    path: Path,
    command: u8,
    control: Option<Point>,
}

impl Tokens<'_> {
    fn skip_separators(&mut self) {
        while self
            .bytes
            .get(self.position)
            .is_some_and(|byte| byte.is_ascii_whitespace() || *byte == b',')
        {
            self.position += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip_separators();
        let byte = *self.bytes.get(self.position)?;
        byte.is_ascii_alphabetic().then(|| {
            self.position += 1;
            byte
        })
    }

    fn number(&mut self) -> Option<f64> {
        self.skip_separators();
        let start = self.position;
        let mut seen_dot = false;
        let mut seen_exponent = false;
        while let Some(&byte) = self.bytes.get(self.position) {
            let accept = match byte {
                b'0'..=b'9' => true,
                b'+' | b'-' => {
                    self.position == start
                        || matches!(self.bytes.get(self.position - 1), Some(b'e' | b'E'))
                }
                b'.' if !seen_dot && !seen_exponent => {
                    seen_dot = true;
                    true
                }
                b'e' | b'E' if !seen_exponent && self.position > start => {
                    seen_exponent = true;
                    true
                }
                _ => false,
            };
            if !accept {
                break;
            }
            self.position += 1;
        }
        let text = str::from_utf8(self.bytes.get(start..self.position)?).ok()?;
        text.parse::<f64>().ok().filter(|value| value.is_finite())
    }

    fn numbers<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut values = [0.0; N];
        for value in &mut values {
            *value = self.number()?;
        }
        Some(values)
    }

    fn at_end(&mut self) -> bool {
        self.skip_separators();
        self.position >= self.bytes.len()
    }
}

impl Builder {
    fn origin(&self, relative: bool) -> Point {
        if relative {
            self.path.current().unwrap_or_default()
        } else {
            Point::default()
        }
    }

    fn point(&self, relative: bool, x: f64, y: f64) -> Point {
        let origin = self.origin(relative);
        Point::new(origin.x + x, origin.y + y)
    }

    fn reflected(&self) -> Point {
        let current = self.path.current().unwrap_or_default();
        self.control.map_or(current, |control| {
            Point::new(2.0 * current.x - control.x, 2.0 * current.y - control.y)
        })
    }

    fn quadratic(&mut self, control: Point, end: Point) {
        let start = self.path.current().unwrap_or_default();
        let lerp = |from: Point, factor: f64| {
            Point::new(
                from.x + (control.x - from.x) * factor,
                from.y + (control.y - from.y) * factor,
            )
        };
        self.path
            .cubic_to(lerp(start, 2.0 / 3.0), lerp(end, 2.0 / 3.0), end);
        self.control = Some(control);
    }

    fn step(&mut self, tokens: &mut Tokens<'_>) -> Option<()> {
        let relative = self.command.is_ascii_lowercase();
        let mut control = None;
        match self.command.to_ascii_uppercase() {
            b'M' => {
                let [x, y] = tokens.numbers()?;
                self.path.move_to(self.point(relative, x, y));
                self.command = if relative { b'l' } else { b'L' };
            }
            b'L' => {
                let [x, y] = tokens.numbers()?;
                self.path.extend_to(self.point(relative, x, y));
            }
            b'H' => {
                let [x] = tokens.numbers()?;
                let current = self.path.current().unwrap_or_default();
                let x = if relative { current.x + x } else { x };
                self.path.extend_to(Point::new(x, current.y));
            }
            b'V' => {
                let [y] = tokens.numbers()?;
                let current = self.path.current().unwrap_or_default();
                let y = if relative { current.y + y } else { y };
                self.path.extend_to(Point::new(current.x, y));
            }
            b'C' => {
                let [x1, y1, x2, y2, x, y] = tokens.numbers()?;
                let second = self.point(relative, x2, y2);
                self.path.cubic_to(
                    self.point(relative, x1, y1),
                    second,
                    self.point(relative, x, y),
                );
                control = Some(second);
            }
            b'S' => {
                let [x2, y2, x, y] = tokens.numbers()?;
                let second = self.point(relative, x2, y2);
                self.path
                    .cubic_to(self.reflected(), second, self.point(relative, x, y));
                control = Some(second);
            }
            b'Q' => {
                let [x1, y1, x, y] = tokens.numbers()?;
                let first = self.point(relative, x1, y1);
                self.quadratic(first, self.point(relative, x, y));
                return Some(());
            }
            b'T' => {
                let [x, y] = tokens.numbers()?;
                self.quadratic(self.reflected(), self.point(relative, x, y));
                return Some(());
            }
            b'A' => {
                let [rx, ry, rotation, large, sweep, x, y] = tokens.numbers()?;
                let end = self.point(relative, x, y);
                self.path.arc_to(
                    Point::new(rx, ry),
                    rotation.to_radians(),
                    large != 0.0,
                    sweep != 0.0,
                    end,
                );
            }
            b'Z' => self.path.close(),
            _ => return None,
        }
        self.control = control;
        Some(())
    }
}

pub fn parse_path_data(data: &str) -> (Path, Option<FillRule>) {
    let mut tokens = Tokens {
        bytes: data.as_bytes(),
        position: 0,
    };
    let mut builder = Builder {
        path: Path::new(),
        command: b'M',
        control: None,
    };
    let mut rule = None;
    while !tokens.at_end() {
        let start = tokens.position;
        if let Some(command) = tokens.command() {
            if command == b'F' {
                rule = tokens.number().map(|value| {
                    if value == 0.0 {
                        FillRule::EvenOdd
                    } else {
                        FillRule::NonZero
                    }
                });
                continue;
            }
            builder.command = command;
            if command.eq_ignore_ascii_case(&b'Z') {
                builder.path.close();
                continue;
            }
        }
        if builder.step(&mut tokens).is_none() || tokens.position == start {
            break;
        }
    }
    (builder.path, rule)
}
