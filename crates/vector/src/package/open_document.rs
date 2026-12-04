use std::collections::HashMap;
use std::f64::consts::TAU;
use std::iter;

use crunch_core::{BoxError, Format};

use super::archive::Archive;
use super::xml::{Element, Node, parse};
use crate::config::MAX_NESTING;
use crate::geometry::{Arc, FillRule, Matrix, Path, Point, parse_path_data};
use crate::svg::{
    Anchor, Canvas, Rect, Rgb, Stroke, Style, Text, font_style, image_format, picture, thumbnail,
};

const CONTENT: &str = "content.xml";
const STYLES: &str = "styles.xml";
const THUMBNAIL: &str = "Thumbnails/thumbnail.png";
const PIXELS_PER_INCH: f64 = 96.0;
const DEFAULT_FONT_SIZE: f64 = 16.0;
const LINE_HEIGHT: f64 = 1.2;
const TAB: char = '\t';
const CUSTOM_VIEW: f64 = 21600.0;

struct Styles<'a> {
    named: HashMap<&'a str, &'a Element>,
    defaults: HashMap<&'a str, &'a Element>,
    gradients: HashMap<&'a str, &'a Element>,
}

struct Renderer<'a, 'b, 'c> {
    styles: &'b Styles<'a>,
    archive: &'b mut Archive<'c>,
    canvas: Canvas,
}

pub fn length(text: &str) -> Option<f64> {
    let text = text.trim();
    let split = text
        .find(|character: char| character.is_ascii_alphabetic() || character == '%')
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let value: f64 = number.trim().parse().ok()?;
    let factor = match unit {
        "cm" => PIXELS_PER_INCH / 2.54,
        "mm" => PIXELS_PER_INCH / 25.4,
        "in" | "inch" => PIXELS_PER_INCH,
        "pt" => PIXELS_PER_INCH / 72.0,
        "pc" => PIXELS_PER_INCH / 6.0,
        _ => 1.0,
    };
    Some(value * factor)
}

fn numbers(text: &str) -> Vec<f64> {
    text.split(|character: char| character == ',' || character.is_whitespace())
        .filter_map(|word| word.parse::<f64>().ok())
        .collect()
}

fn transform_list(text: &str) -> Matrix {
    text.split(')').fold(Matrix::IDENTITY, |matrix, part| {
        let Some((name, arguments)) = part.split_once('(') else {
            return matrix;
        };
        let values: Vec<f64> = arguments.split_whitespace().filter_map(length).collect();
        let step = match (name.trim(), values.as_slice()) {
            ("rotate", [angle]) => Matrix::rotate(-angle),
            ("translate", [x, y]) => Matrix::translate(*x, *y),
            ("translate", [x]) => Matrix::translate(*x, 0.0),
            ("scale", [x, y]) => Matrix::scale(*x, *y),
            ("skewX", [angle]) => Matrix::new(1.0, 0.0, angle.tan(), 1.0, 0.0, 0.0),
            ("matrix", values) => Matrix::from_slice(values).unwrap_or(Matrix::IDENTITY),
            _ => Matrix::IDENTITY,
        };
        matrix.then(step)
    })
}

impl<'a> Styles<'a> {
    fn collect(documents: &[&'a Element]) -> Self {
        let mut styles = Self {
            named: HashMap::new(),
            defaults: HashMap::new(),
            gradients: HashMap::new(),
        };
        for document in documents {
            styles.scan(document, 0);
        }
        styles
    }

    fn scan(&mut self, element: &'a Element, depth: usize) {
        if depth > MAX_NESTING {
            return;
        }
        match element.name.as_str() {
            "style" | "page-layout" | "master-page" => {
                if let Some(name) = element.attribute("style:name") {
                    self.named.insert(name, element);
                }
            }
            "default-style" => {
                if let Some(family) = element.attribute("style:family") {
                    self.defaults.insert(family, element);
                }
            }
            "linear-gradient" | "gradient" | "radial-gradient" => {
                if let Some(name) = element.attribute("draw:name") {
                    self.gradients.insert(name, element);
                }
            }
            _ => {}
        }
        element
            .elements()
            .for_each(|child| self.scan(child, depth + 1));
    }

    fn property(&self, style: Option<&str>, group: &str, name: &str) -> Option<&'a str> {
        let mut current = style.and_then(|style| self.named.get(style).copied());
        let mut family = None;
        for _ in 0..MAX_NESTING {
            let Some(element) = current else {
                break;
            };
            family = family.or_else(|| element.attribute("style:family"));
            if let Some(value) = element
                .child(group)
                .and_then(|properties| properties.attribute(name))
            {
                return Some(value);
            }
            current = element
                .attribute("style:parent-style-name")
                .and_then(|parent| self.named.get(parent).copied());
        }
        self.defaults
            .get(family.unwrap_or("graphic"))
            .and_then(|default| default.child(group))
            .and_then(|properties| properties.attribute(name))
    }

    fn page_size(&self, page: &Element) -> Option<Point> {
        let master = self.named.get(page.attribute("draw:master-page-name")?)?;
        let layout = self
            .named
            .get(master.attribute("style:page-layout-name")?)?;
        let properties = layout.child("page-layout-properties")?;
        Some(Point::new(
            length(properties.attribute("fo:page-width")?)?,
            length(properties.attribute("fo:page-height")?)?,
        ))
    }

    fn style(&self, element: &Element) -> Style {
        let name = element.attribute("draw:style-name");
        let graphic = |key: &str| self.property(name, "graphic-properties", key);
        let fill = match graphic("draw:fill") {
            Some("none") => None,
            Some("gradient") => graphic("draw:fill-gradient-name")
                .and_then(|gradient| self.gradients.get(gradient))
                .and_then(|gradient| gradient.attribute("draw:start-color"))
                .and_then(Rgb::hex),
            _ => graphic("draw:fill-color").and_then(Rgb::hex),
        };
        let stroke = (graphic("draw:stroke") != Some("none")).then(|| Stroke {
            color: graphic("svg:stroke-color")
                .and_then(Rgb::hex)
                .unwrap_or(Rgb::BLACK),
            width: graphic("svg:stroke-width")
                .and_then(length)
                .filter(|width| *width > 0.0)
                .unwrap_or(1.0),
        });
        let rule = if graphic("draw:fill-rule") == Some("nonzero") {
            FillRule::NonZero
        } else {
            FillRule::EvenOdd
        };
        Style { fill, rule, stroke }
    }
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut archive = Archive::open(input)?;
    let content = parse(&archive.read_text(CONTENT)?)?;
    let styles_document = archive
        .read_text(STYLES)
        .ok()
        .and_then(|text| parse(&text).ok());
    let documents: Vec<&Element> = iter::once(&content)
        .chain(styles_document.as_ref())
        .collect();
    let styles = Styles::collect(&documents);
    let drawing = content.find("page", MAX_NESTING).map(|page| {
        let mut renderer = Renderer {
            styles: &styles,
            archive: &mut archive,
            canvas: Canvas::new(),
        };
        renderer
            .shapes(page, Matrix::IDENTITY, 0)
            .map(|()| (renderer.canvas, styles.page_size(page)))
    });
    match drawing {
        Some(Ok((canvas, size))) if !canvas.is_empty() => {
            canvas.finish(size.map(|size| Rect::spanning(Point::default(), size)))
        }
        _ => thumbnail(&archive.read(THUMBNAIL)?, Format::Png),
    }
}

impl Renderer<'_, '_, '_> {
    fn shapes(
        &mut self,
        parent: &Element,
        transform: Matrix,
        depth: usize,
    ) -> Result<(), BoxError> {
        if depth > MAX_NESTING {
            return Ok(());
        }
        parent
            .elements()
            .try_for_each(|element| match element.name.as_str() {
                "g" | "a" => self.shapes(element, transform, depth + 1),
                "frame" => self.frame(element, transform),
                "line" | "connector" | "measure" => self.line(element, transform),
                "rect" | "ellipse" | "circle" | "polyline" | "polygon" | "path"
                | "custom-shape" => self.shape(element, transform),
                _ => Ok(()),
            })
    }

    fn placement(element: &Element, transform: Matrix) -> (Matrix, Point) {
        let value = |name: &str| element.attribute(name).and_then(length).unwrap_or(0.0);
        let size = Point::new(value("svg:width"), value("svg:height"));
        let local = element.attribute("draw:transform").map_or_else(
            || Matrix::translate(value("svg:x"), value("svg:y")),
            transform_list,
        );
        (local.then(transform), size)
    }

    fn line(&mut self, element: &Element, transform: Matrix) -> Result<(), BoxError> {
        let value = |name: &str| element.attribute(name).and_then(length).unwrap_or(0.0);
        let local = element
            .attribute("draw:transform")
            .map_or(Matrix::IDENTITY, transform_list);
        let path = Path::polyline(
            [
                Point::new(value("svg:x1"), value("svg:y1")),
                Point::new(value("svg:x2"), value("svg:y2")),
            ],
            false,
        );
        let style = Style {
            fill: None,
            ..self.styles.style(element)
        };
        self.canvas
            .draw(&path.transform(local.then(transform)), &style)
    }

    fn shape(&mut self, element: &Element, transform: Matrix) -> Result<(), BoxError> {
        let (placement, size) = Self::placement(element, transform);
        let (path, closed) = geometry(element, size);
        let mut style = self.styles.style(element);
        if !closed {
            style.fill = None;
        }
        self.canvas.draw(&path.transform(placement), &style)?;
        self.paragraphs(element, placement, size, true)
    }

    fn frame(&mut self, element: &Element, transform: Matrix) -> Result<(), BoxError> {
        let (placement, size) = Self::placement(element, transform);
        if let Some(image) = element.child("image")
            && let Some(href) = image.attribute("xlink:href")
            && let Some(format) = image_format(href)
            && let Ok(bytes) = self.archive.read(href)
            && let Ok(picture) = picture(&bytes, format)
        {
            let scale = Matrix::scale(
                size.x / picture.size.x.max(1.0),
                size.y / picture.size.y.max(1.0),
            );
            self.canvas
                .image(&picture.href, scale.then(placement), picture.size)?;
        }
        match element.child("text-box") {
            Some(text_box) => self.paragraphs(text_box, placement, size, false),
            None => Ok(()),
        }
    }

    fn paragraphs(
        &mut self,
        holder: &Element,
        placement: Matrix,
        size: Point,
        centered: bool,
    ) -> Result<(), BoxError> {
        let lines: Vec<(&Element, String)> = holder
            .elements()
            .filter(|child| matches!(child.name.as_str(), "p" | "h"))
            .map(|paragraph| (paragraph, paragraph_text(paragraph)))
            .collect();
        let sizes: Vec<f64> = lines
            .iter()
            .map(|(paragraph, _)| self.font_size(paragraph))
            .collect();
        let total: f64 = sizes.iter().map(|size| size * LINE_HEIGHT).sum();
        let mut baseline = if centered {
            (size.y - total) / 2.0
        } else {
            0.0
        };
        for ((paragraph, content), font_size) in lines.iter().zip(sizes) {
            baseline += font_size;
            let x = if centered { size.x / 2.0 } else { 0.0 };
            let style = text_style(paragraph);
            let property = |name: &str| self.styles.property(style, "text-properties", name);
            let (family, bold, italic) =
                font_style(property("style:font-name").unwrap_or_default());
            self.canvas.text(&Text {
                content,
                placement: Matrix::translate(x, baseline).then(placement),
                size: font_size,
                color: property("fo:color")
                    .and_then(Rgb::hex)
                    .unwrap_or(Rgb::BLACK),
                font: Some(&family),
                anchor: if centered {
                    Anchor::Middle
                } else {
                    Anchor::Start
                },
                bold: bold || property("fo:font-weight") == Some("bold"),
                italic: italic || property("fo:font-style") == Some("italic"),
            })?;
            baseline += font_size * (LINE_HEIGHT - 1.0);
        }
        Ok(())
    }

    fn font_size(&self, paragraph: &Element) -> f64 {
        self.styles
            .property(text_style(paragraph), "text-properties", "fo:font-size")
            .and_then(length)
            .unwrap_or(DEFAULT_FONT_SIZE)
    }
}

fn text_style(paragraph: &Element) -> Option<&str> {
    paragraph
        .elements()
        .find(|child| child.name == "span")
        .and_then(|span| span.attribute("text:style-name"))
        .or_else(|| paragraph.attribute("text:style-name"))
}

fn paragraph_text(element: &Element) -> String {
    let mut text = String::new();
    push_text(element, &mut text, 0);
    text
}

fn push_text(element: &Element, text: &mut String, depth: usize) {
    if depth > MAX_NESTING {
        return;
    }
    for node in &element.children {
        match node {
            Node::Text(content) => text.push_str(content),
            Node::Element(child) => match child.name.as_str() {
                "s" => {
                    let count = child
                        .attribute("text:c")
                        .and_then(|count| count.parse::<usize>().ok())
                        .unwrap_or(1)
                        .min(MAX_NESTING);
                    text.extend(iter::repeat_n(' ', count));
                }
                "tab" => text.push(TAB),
                "line-break" => text.push(' '),
                _ => push_text(child, text, depth + 1),
            },
        }
    }
}

fn view_box(element: &Element, default: f64) -> Rect {
    match element.attribute("svg:viewBox").map(numbers).as_deref() {
        Some([x, y, width, height]) => {
            Rect::spanning(Point::new(*x, *y), Point::new(x + width, y + height))
        }
        _ => Rect::spanning(Point::default(), Point::new(default, default)),
    }
}

fn fit(path: &Path, view: Rect, size: Point) -> Path {
    let scale = Matrix::translate(-view.left, -view.top).then(Matrix::scale(
        size.x / view.width().max(f64::EPSILON),
        size.y / view.height().max(f64::EPSILON),
    ));
    path.transform(scale)
}

fn ellipse(element: &Element, size: Point) -> (Path, bool) {
    let center = Point::new(size.x / 2.0, size.y / 2.0);
    let kind = element.attribute("draw:kind").unwrap_or("full");
    if kind == "full" {
        return (Path::ellipse(center, center), true);
    }
    let angle = |name: &str| {
        element
            .attribute(name)
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    let start = -angle("draw:start-angle").to_radians();
    let sweep = -(angle("draw:end-angle") - angle("draw:start-angle"))
        .to_radians()
        .rem_euclid(TAU);
    let mut path = Path::new();
    path.arc(Arc {
        center,
        radii: center,
        start,
        sweep,
    });
    match kind {
        "section" => {
            path.line_to(center);
            path.close();
            (path, true)
        }
        "cut" => {
            path.close();
            (path, true)
        }
        _ => (path, false),
    }
}

fn geometry(element: &Element, size: Point) -> (Path, bool) {
    match element.name.as_str() {
        "rect" => {
            let radius = element
                .attribute("draw:corner-radius")
                .and_then(length)
                .unwrap_or(0.0);
            (
                Path::rounded_rect(Point::default(), size, Point::new(radius, radius)),
                true,
            )
        }
        "ellipse" | "circle" => ellipse(element, size),
        "polyline" | "polygon" => {
            let points = element
                .attribute("draw:points")
                .map(numbers)
                .unwrap_or_default();
            let closed = element.name == "polygon";
            let path = Path::polyline(
                points
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| Point::new(pair[0], pair[1])),
                closed,
            );
            (fit(&path, view_box(element, 1.0), size), closed)
        }
        "path" => {
            let (path, _) = parse_path_data(element.attribute("svg:d").unwrap_or_default());
            let closed = path.has_closed_figure();
            (fit(&path, view_box(element, 1.0), size), closed)
        }
        _ => custom_shape(element, size),
    }
}

fn custom_shape(element: &Element, size: Point) -> (Path, bool) {
    let Some(geometry) = element.child("enhanced-geometry") else {
        return (Path::rect(Point::default(), size), true);
    };
    let kind = geometry.attribute("draw:type").unwrap_or_default();
    if let Some(path) = geometry
        .attribute("draw:enhanced-path")
        .and_then(enhanced_path)
    {
        return (fit(&path, view_box(geometry, CUSTOM_VIEW), size), true);
    }
    if kind.contains("ellipse") || kind.contains("circle") {
        let center = Point::new(size.x / 2.0, size.y / 2.0);
        return (Path::ellipse(center, center), true);
    }
    (Path::rect(Point::default(), size), true)
}

fn enhanced_path(text: &str) -> Option<Path> {
    if text.contains('?') || text.contains('$') {
        return None;
    }
    let mut path = Path::new();
    let mut command = 'M';
    let mut pending: Vec<f64> = Vec::new();
    for word in text.split_whitespace() {
        if let Ok(value) = word.parse::<f64>() {
            pending.push(value);
            let needed = match command {
                'M' | 'L' => 2,
                'C' => 6,
                _ => return None,
            };
            if pending.len() == needed {
                let points: Vec<Point> = pending
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| Point::new(pair[0], pair[1]))
                    .collect();
                match (command, points.as_slice()) {
                    ('M', [point]) => path.move_to(*point),
                    ('L', [point]) => path.extend_to(*point),
                    ('C', [first, second, end]) => path.cubic_to(*first, *second, *end),
                    _ => return None,
                }
                pending.clear();
            }
            continue;
        }
        match word {
            "M" | "L" | "C" => command = word.chars().next()?,
            "Z" => path.close(),
            "N" | "F" | "S" => {}
            _ => return None,
        }
    }
    (!path.is_empty()).then_some(path)
}
