use std::collections::HashMap;

use crunch_core::{BoxError, Format};

use super::archive::{Archive, resolve};
use super::xml::{Element, parse};
use crate::config::MAX_NESTING;
use crate::geometry::{FillRule, Matrix, Path, Point, parse_path_data};
use crate::svg::{Anchor, Canvas, Rect, Rgb, Stroke, Style, Text, image_format, picture};

const RELATIONSHIPS: &str = "_rels/.rels";
const FIXED_REPRESENTATION: &str = "/fixedrepresentation";
const SEQUENCE_EXTENSION: &str = ".fdseq";
const STATIC_RESOURCE: &str = "{StaticResource";

struct Renderer<'a, 'b, 'c> {
    archive: &'b mut Archive<'a>,
    page: String,
    canvas: Canvas,
    resources: HashMap<&'c str, &'c Element>,
}

struct ImageFill {
    name: String,
    format: Format,
    viewport: [f64; 4],
    transform: Matrix,
}

enum Paint {
    Solid(Rgb),
    Image(ImageFill),
}

fn numbers(text: &str) -> Vec<f64> {
    text.split(|character: char| character == ',' || character.is_whitespace())
        .filter_map(|word| word.trim().parse::<f64>().ok())
        .collect()
}

fn points(text: &str) -> Vec<Point> {
    numbers(text)
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Point::new(pair[0], pair[1]))
        .collect()
}

fn matrix(text: &str) -> Option<Matrix> {
    Matrix::from_slice(&numbers(text))
}

fn color(text: &str) -> Option<Rgb> {
    let text = text.trim();
    if let Some(values) = text.strip_prefix("sc#") {
        let channels = numbers(values);
        let (alpha, rgb) = match channels.as_slice() {
            [alpha, red, green, blue] => (*alpha, (*red, *green, *blue)),
            [red, green, blue] => (1.0, (*red, *green, *blue)),
            _ => return None,
        };
        return (alpha > 0.0).then(|| Rgb::from_unit(rgb.0, rgb.1, rgb.2));
    }
    let transparent = text.len() == 9 && text.get(1..3) == Some("00");
    Rgb::hex(text).filter(|_| !transparent)
}

fn static_key(text: &str) -> Option<&str> {
    text.trim()
        .strip_prefix(STATIC_RESOURCE)
        .and_then(|rest| rest.strip_suffix('}'))
        .map(str::trim)
}

fn first_page(archive: &mut Archive<'_>) -> Result<String, BoxError> {
    let sequence = archive
        .read_text(RELATIONSHIPS)
        .ok()
        .and_then(|text| parse(&text).ok())
        .and_then(|relationships| {
            relationships
                .elements()
                .find(|relation| {
                    relation
                        .attribute("Type")
                        .is_some_and(|kind| kind.ends_with(FIXED_REPRESENTATION))
                })
                .and_then(|relation| relation.attribute("Target"))
                .map(|target| resolve("", target))
        })
        .or_else(|| {
            archive
                .names()
                .into_iter()
                .find(|name| name.to_ascii_lowercase().ends_with(SEQUENCE_EXTENSION))
        })
        .ok_or("the package has no fixed document sequence")?;
    let document = reference(archive, &sequence, "DocumentReference")?;
    reference(archive, &document, "PageContent")
}

fn reference(archive: &mut Archive<'_>, part: &str, element: &str) -> Result<String, BoxError> {
    let root = parse(&archive.read_text(part)?)?;
    let source = root
        .find(element, MAX_NESTING)
        .and_then(|found| found.attribute("Source"))
        .ok_or_else(|| format!("{part} has no {element}"))?;
    Ok(resolve(part, source))
}

fn collect_resources<'c>(
    element: &'c Element,
    resources: &mut HashMap<&'c str, &'c Element>,
    depth: usize,
) {
    if depth > MAX_NESTING {
        return;
    }
    if element.name == "ResourceDictionary" {
        element.elements().for_each(|resource| {
            if let Some(key) = resource.attribute("Key") {
                resources.insert(key, resource);
            }
        });
    }
    element
        .elements()
        .for_each(|child| collect_resources(child, resources, depth + 1));
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut archive = Archive::open(input)?;
    let page = first_page(&mut archive)?;
    let root = parse(&archive.read_text(&page)?)?;
    let size = Point::new(
        root.attribute("Width")
            .and_then(|width| width.parse().ok())
            .unwrap_or(0.0),
        root.attribute("Height")
            .and_then(|height| height.parse().ok())
            .unwrap_or(0.0),
    );
    let mut resources = HashMap::new();
    collect_resources(&root, &mut resources, 0);
    let mut renderer = Renderer {
        archive: &mut archive,
        page,
        canvas: Canvas::new(),
        resources,
    };
    renderer.children(&root, Matrix::IDENTITY, 0)?;
    renderer
        .canvas
        .finish(Some(Rect::spanning(Point::default(), size)))
}

impl Renderer<'_, '_, '_> {
    fn children(
        &mut self,
        element: &Element,
        transform: Matrix,
        depth: usize,
    ) -> Result<(), BoxError> {
        if depth > MAX_NESTING {
            return Ok(());
        }
        element
            .elements()
            .try_for_each(|child| match child.name.as_str() {
                "Canvas" => {
                    let local = self.transform(child, "Canvas");
                    self.children(child, local.then(transform), depth + 1)
                }
                "Path" => self.path(child, transform),
                "Glyphs" => self.glyphs(child, transform),
                _ => Ok(()),
            })
    }

    fn property<'e>(
        &'e self,
        element: &'e Element,
        owner: &str,
        name: &str,
    ) -> Option<&'e Element> {
        let nested = format!("{owner}.{name}");
        element
            .child(&nested)
            .and_then(|holder| holder.elements().next())
            .or_else(|| {
                element
                    .attribute(name)
                    .and_then(static_key)
                    .and_then(|key| self.resources.get(key).copied())
            })
    }

    fn transform(&self, element: &Element, owner: &str) -> Matrix {
        element
            .attribute("RenderTransform")
            .filter(|text| static_key(text).is_none())
            .and_then(matrix)
            .or_else(|| {
                self.property(element, owner, "RenderTransform")
                    .and_then(|transform| transform.attribute("Matrix"))
                    .and_then(matrix)
            })
            .unwrap_or(Matrix::IDENTITY)
    }

    fn paint(&self, element: &Element, owner: &str, name: &str) -> Option<Paint> {
        if let Some(text) = element.attribute(name)
            && static_key(text).is_none()
        {
            return color(text).map(Paint::Solid);
        }
        let brush = self.property(element, owner, name)?;
        match brush.name.as_str() {
            "SolidColorBrush" => brush.attribute("Color").and_then(color).map(Paint::Solid),
            "ImageBrush" => self.image_fill(brush).map(Paint::Image),
            "LinearGradientBrush" | "RadialGradientBrush" => brush
                .find("GradientStop", MAX_NESTING)
                .and_then(|stop| stop.attribute("Color"))
                .and_then(color)
                .map(Paint::Solid),
            _ => None,
        }
    }

    fn geometry(&self, element: &Element) -> (Path, FillRule) {
        if let Some(data) = element
            .attribute("Data")
            .filter(|text| static_key(text).is_none())
        {
            let (path, rule) = parse_path_data(data);
            return (path, rule.unwrap_or(FillRule::EvenOdd));
        }
        let Some(geometry) = self.property(element, "Path", "Data") else {
            return (Path::new(), FillRule::EvenOdd);
        };
        let rule = if geometry.attribute("FillRule") == Some("NonZero") {
            FillRule::NonZero
        } else {
            FillRule::EvenOdd
        };
        let mut path = geometry
            .attribute("Figures")
            .map(|figures| parse_path_data(figures).0)
            .unwrap_or_default();
        geometry
            .elements()
            .filter(|figure| figure.name == "PathFigure")
            .for_each(|figure| path.append(&figure_path(figure)));
        let local = geometry
            .attribute("Transform")
            .and_then(matrix)
            .unwrap_or(Matrix::IDENTITY);
        (path.transform(local), rule)
    }

    fn path(&mut self, element: &Element, transform: Matrix) -> Result<(), BoxError> {
        let transform = self.transform(element, "Path").then(transform);
        let (path, rule) = self.geometry(element);
        let fill = self.paint(element, "Path", "Fill");
        let stroke = self.paint(element, "Path", "Stroke");
        if let Some(Paint::Image(image)) = &fill {
            self.image(image, transform)?;
        }
        let width = element
            .attribute("StrokeThickness")
            .and_then(|width| width.parse::<f64>().ok())
            .unwrap_or(1.0);
        let style = Style {
            fill: match fill {
                Some(Paint::Solid(color)) => Some(color),
                _ => None,
            },
            rule,
            stroke: match stroke {
                Some(Paint::Solid(color)) => Some(Stroke {
                    color,
                    width: width * transform.length_scale(),
                }),
                _ => None,
            },
        };
        self.canvas.draw(&path.transform(transform), &style)
    }

    fn image_fill(&self, brush: &Element) -> Option<ImageFill> {
        let name = resolve(&self.page, brush.attribute("ImageSource")?);
        let format = image_format(&name)?;
        let viewport = match numbers(brush.attribute("Viewport")?).as_slice() {
            [x, y, width, height] => [*x, *y, *width, *height],
            _ => return None,
        };
        let transform = brush
            .attribute("Transform")
            .and_then(matrix)
            .unwrap_or(Matrix::IDENTITY);
        Some(ImageFill {
            name,
            format,
            viewport,
            transform,
        })
    }

    fn image(&mut self, fill: &ImageFill, transform: Matrix) -> Result<(), BoxError> {
        let Ok(picture) = self
            .archive
            .read(&fill.name)
            .and_then(|bytes| picture(&bytes, fill.format))
        else {
            return Ok(());
        };
        let [x, y, width, height] = fill.viewport;
        let placement = Matrix::scale(
            width / picture.size.x.max(1.0),
            height / picture.size.y.max(1.0),
        )
        .then(Matrix::translate(x, y))
        .then(fill.transform)
        .then(transform);
        self.canvas.image(&picture.href, placement, picture.size)
    }

    fn glyphs(&mut self, element: &Element, transform: Matrix) -> Result<(), BoxError> {
        let transform = self.transform(element, "Glyphs").then(transform);
        let number = |name: &str| {
            element
                .attribute(name)
                .and_then(|value| value.parse::<f64>().ok())
        };
        let (Some(x), Some(y), Some(size)) = (
            number("OriginX"),
            number("OriginY"),
            number("FontRenderingEmSize"),
        ) else {
            return Ok(());
        };
        let content = element.attribute("UnicodeString").unwrap_or_default();
        let content = content.strip_prefix("{}").unwrap_or(content);
        let Some(Paint::Solid(color)) = self.paint(element, "Glyphs", "Fill") else {
            return Ok(());
        };
        let simulation = element.attribute("StyleSimulations").unwrap_or_default();
        self.canvas.text(&Text {
            content,
            placement: Matrix::translate(x, y).then(transform),
            size,
            color,
            font: None,
            anchor: Anchor::Start,
            bold: simulation.contains("Bold"),
            italic: simulation.contains("Italic"),
        })
    }
}

fn figure_path(figure: &Element) -> Path {
    let mut path = Path::new();
    let Some(start) = figure
        .attribute("StartPoint")
        .and_then(|text| points(text).first().copied())
    else {
        return path;
    };
    path.move_to(start);
    figure
        .elements()
        .for_each(|segment| segment_path(&mut path, segment));
    if figure.attribute("IsClosed") == Some("true") {
        path.close();
    }
    path
}

fn segment_path(path: &mut Path, segment: &Element) {
    let list = segment.attribute("Points").map(points).unwrap_or_default();
    match segment.name.as_str() {
        "PolyLineSegment" => list.iter().for_each(|point| path.line_to(*point)),
        "PolyBezierSegment" => list
            .as_chunks::<3>()
            .0
            .iter()
            .for_each(|chunk| path.cubic_to(chunk[0], chunk[1], chunk[2])),
        "PolyQuadraticBezierSegment" => list.as_chunks::<2>().0.iter().for_each(|chunk| {
            let start = path.current().unwrap_or_default();
            let lerp = |from: Point| {
                Point::new(
                    from.x + (chunk[0].x - from.x) * 2.0 / 3.0,
                    from.y + (chunk[0].y - from.y) * 2.0 / 3.0,
                )
            };
            path.cubic_to(lerp(start), lerp(chunk[1]), chunk[1]);
        }),
        "ArcSegment" => {
            let end = segment
                .attribute("Point")
                .and_then(|text| points(text).first().copied());
            let radii = segment
                .attribute("Size")
                .and_then(|text| points(text).first().copied());
            if let (Some(end), Some(radii)) = (end, radii) {
                let rotation = segment
                    .attribute("RotationAngle")
                    .and_then(|angle| angle.parse::<f64>().ok())
                    .unwrap_or(0.0);
                path.arc_to(
                    radii,
                    rotation.to_radians(),
                    segment.attribute("IsLargeArc") == Some("true"),
                    segment.attribute("SweepDirection") == Some("Clockwise"),
                    end,
                );
            }
        }
        _ => {}
    }
}
