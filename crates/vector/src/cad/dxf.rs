use std::fmt::{self, Write};
use std::io::Cursor;

use crunch_core::BoxError;
use dxf::Drawing;
use dxf::entities::EntityType;

use crate::config::{STROKE_COLOR, STROKE_RATIO};

#[derive(Clone, Copy)]
struct Bounds {
    left: f64,
    bottom: f64,
    right: f64,
    top: f64,
}

impl Bounds {
    const EMPTY: Self = Self {
        left: f64::INFINITY,
        bottom: f64::INFINITY,
        right: f64::NEG_INFINITY,
        top: f64::NEG_INFINITY,
    };

    fn include(self, (x, y): (f64, f64)) -> Self {
        Self {
            left: self.left.min(x),
            bottom: self.bottom.min(y),
            right: self.right.max(x),
            top: self.top.max(y),
        }
    }
}

pub fn to_svg(input: &[u8]) -> Result<String, BoxError> {
    let drawing = Drawing::load(&mut Cursor::new(input))?;
    let bounds = drawing
        .entities()
        .flat_map(|entity| extent(&entity.specific))
        .fold(Bounds::EMPTY, Bounds::include);
    if bounds.left > bounds.right {
        return Err("the drawing has no lines, curves or text".into());
    }
    let (width, height) = (bounds.right - bounds.left, bounds.top - bounds.bottom);
    let mut svg = String::new();
    write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {width} {height}" width="{width}" height="{height}"><g transform="scale(1,-1)" fill="none" stroke="{STROKE_COLOR}" stroke-width="{}">"#,
        bounds.left,
        -bounds.top,
        width.max(height) * STROKE_RATIO,
    )?;
    drawing
        .entities()
        .try_for_each(|entity| push_shape(&mut svg, &entity.specific))?;
    svg.push_str("</g></svg>");
    Ok(svg)
}

fn extent(shape: &EntityType) -> Vec<(f64, f64)> {
    match shape {
        EntityType::Line(line) => vec![(line.p1.x, line.p1.y), (line.p2.x, line.p2.y)],
        EntityType::Circle(circle) => square(circle.center.x, circle.center.y, circle.radius),
        EntityType::Arc(arc) => square(arc.center.x, arc.center.y, arc.radius),
        EntityType::Ellipse(ellipse) => square(
            ellipse.center.x,
            ellipse.center.y,
            ellipse.major_axis.x.hypot(ellipse.major_axis.y),
        ),
        EntityType::LwPolyline(polyline) => polyline
            .vertices
            .iter()
            .map(|vertex| (vertex.x, vertex.y))
            .collect(),
        EntityType::Polyline(polyline) => polyline
            .vertices()
            .map(|vertex| (vertex.location.x, vertex.location.y))
            .collect(),
        EntityType::Text(text) => vec![(text.location.x, text.location.y)],
        _ => Vec::new(),
    }
}

fn square(x: f64, y: f64, radius: f64) -> Vec<(f64, f64)> {
    vec![(x - radius, y - radius), (x + radius, y + radius)]
}

fn push_shape(svg: &mut String, shape: &EntityType) -> fmt::Result {
    match shape {
        EntityType::Line(line) => write!(
            svg,
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}"/>"#,
            line.p1.x, line.p1.y, line.p2.x, line.p2.y
        ),
        EntityType::Circle(circle) => write!(
            svg,
            r#"<circle cx="{}" cy="{}" r="{}"/>"#,
            circle.center.x, circle.center.y, circle.radius
        ),
        EntityType::Arc(arc) => {
            let point = |degrees: f64| {
                let (sin, cos) = degrees.to_radians().sin_cos();
                (
                    arc.center.x + arc.radius * cos,
                    arc.center.y + arc.radius * sin,
                )
            };
            let ((x1, y1), (x2, y2)) = (point(arc.start_angle), point(arc.end_angle));
            let large = u8::from((arc.end_angle - arc.start_angle).rem_euclid(360.0) > 180.0);
            write!(
                svg,
                r#"<path d="M{x1} {y1}A{r} {r} 0 {large} 1 {x2} {y2}"/>"#,
                r = arc.radius
            )
        }
        EntityType::Ellipse(ellipse) => {
            let major = ellipse.major_axis.x.hypot(ellipse.major_axis.y);
            write!(
                svg,
                r#"<ellipse cx="{x}" cy="{y}" rx="{major}" ry="{}" transform="rotate({} {x} {y})"/>"#,
                major * ellipse.minor_axis_ratio,
                ellipse
                    .major_axis
                    .y
                    .atan2(ellipse.major_axis.x)
                    .to_degrees(),
                x = ellipse.center.x,
                y = ellipse.center.y,
            )
        }
        EntityType::LwPolyline(polyline) => push_points(
            svg,
            polyline.is_closed(),
            polyline.vertices.iter().map(|vertex| (vertex.x, vertex.y)),
        ),
        EntityType::Polyline(polyline) => push_points(
            svg,
            polyline.is_closed(),
            polyline
                .vertices()
                .map(|vertex| (vertex.location.x, vertex.location.y)),
        ),
        EntityType::Text(text) => write!(
            svg,
            r#"<text transform="translate({} {}) scale(1,-1)" font-size="{}" fill="{STROKE_COLOR}" stroke="none">{}</text>"#,
            text.location.x,
            text.location.y,
            text.text_height,
            text.value.replace('&', "&amp;").replace('<', "&lt;"),
        ),
        _ => Ok(()),
    }
}

fn push_points(
    svg: &mut String,
    closed: bool,
    points: impl Iterator<Item = (f64, f64)>,
) -> fmt::Result {
    svg.push_str(if closed {
        "<polygon points=\""
    } else {
        "<polyline points=\""
    });
    points
        .into_iter()
        .try_for_each(|(x, y)| write!(svg, "{x},{y} "))?;
    svg.push_str("\"/>");
    Ok(())
}
