use super::graphics::Graphics;
use super::op::{PaintOp, TextOp};
use super::resources::{FONT_UNITS, ImageData};
use super::runtime::{Core, ImageSpec, needed};
use super::value::{Fault, Outcome, Span, Value};
use crate::config::TEXT_ADVANCE;
use crate::geometry::{Matrix, Point};
use crate::number::count_to_f64;
use crate::svg::{Anchor, Rgb, Text, font_style, rgb_picture};

const MAX_PIXELS: usize = 16 * 1024 * 1024;
const DEFAULT_SIZE: f64 = 12.0;

impl Graphics {
    pub fn text(&mut self, core: &mut Core<'_>, op: TextOp) -> Outcome<()> {
        match op {
            TextOp::FindFont => {
                let key = core.pop()?;
                let font = core.find_font(key)?;
                core.push(Value::Dict(font))
            }
            TextOp::ScaleFont | TextOp::MakeFont => {
                let matrix = core.pop_font_matrix()?;
                let font = core.pop()?.dict()?;
                let scaled = core.transform_font(font, matrix)?;
                core.push(Value::Dict(scaled))
            }
            TextOp::SetFont => {
                self.state.font = Some(core.pop()?.dict()?);
                Ok(())
            }
            TextOp::SelectFont => {
                let matrix = core.pop_font_matrix()?;
                let key = core.pop()?;
                let font = core.find_font(key)?;
                self.state.font = Some(core.transform_font(font, matrix)?);
                Ok(())
            }
            TextOp::CurrentFont => {
                let font = match self.state.font {
                    Some(font) => font,
                    None => core.default_font()?,
                };
                core.push(Value::Dict(font))
            }
            TextOp::DefineFont => core.define_font(),
            TextOp::StringWidth => {
                let string = core.pop()?.string()?;
                let advance = self.text_advance(core, string.length);
                let user = self
                    .state
                    .ctm
                    .inverse()
                    .ok_or(Fault::Range)?
                    .apply_vector(advance);
                core.push(Value::Real(user.x))?;
                core.push(Value::Real(user.y))
            }
            _ => self.show(core, op),
        }
    }

    fn text_space(&self, core: &mut Core<'_>) -> Matrix {
        let matrix = self.state.font.map_or(
            Matrix::scale(DEFAULT_SIZE * FONT_UNITS, DEFAULT_SIZE * FONT_UNITS),
            |font| core.font_matrix(font),
        );
        let ctm = self.state.ctm;
        matrix.then(Matrix::new(ctm.a, ctm.b, ctm.c, ctm.d, 0.0, 0.0))
    }

    fn text_advance(&self, core: &mut Core<'_>, characters: usize) -> Point {
        self.text_space(core).apply_vector(Point::new(
            TEXT_ADVANCE / FONT_UNITS * count_to_f64(characters),
            0.0,
        ))
    }

    fn show(&mut self, core: &mut Core<'_>, op: TextOp) -> Outcome<()> {
        let string = match op {
            TextOp::XShow => {
                core.pop()?;
                core.pop()?.string()?
            }
            TextOp::KShow => {
                let string = core.pop()?.string()?;
                core.pop()?;
                string
            }
            _ => {
                let string = core.pop()?.string()?;
                let extra = match op {
                    TextOp::AShow => 2,
                    TextOp::WidthShow => 3,
                    TextOp::AWidthShow => 5,
                    _ => 0,
                };
                core.discard(extra)?;
                string
            }
        };
        self.draw_text(core, string)
    }

    fn draw_text(&mut self, core: &mut Core<'_>, string: Span) -> Outcome<()> {
        let origin = self
            .state
            .path
            .current()
            .ok_or(Fault::Unsupported("nocurrentpoint"))?;
        let content = core.string_text(string);
        let space = Matrix::scale(1.0 / FONT_UNITS, 1.0 / FONT_UNITS).then(self.text_space(core));
        let size = space.length_scale();
        let name = self
            .state
            .font
            .map(|font| core.font_name(font))
            .unwrap_or_default();
        let (font, bold, italic) = font_style(&name);
        if size > 0.0 {
            let placement = Matrix::scale(1.0 / size, -1.0 / size)
                .then(space)
                .then(Matrix::translate(origin.x, origin.y));
            self.canvas
                .text(&Text {
                    content: &content,
                    placement,
                    size,
                    color: self.state.color,
                    font: Some(&font),
                    anchor: Anchor::Start,
                    bold,
                    italic,
                })
                .map_err(|_| Fault::Limit)?;
        }
        let advance = self.text_advance(core, string.length);
        self.state
            .path
            .move_to(Point::new(origin.x + advance.x, origin.y + advance.y));
        Ok(())
    }

    pub fn image(&mut self, core: &mut Core<'_>, op: PaintOp) -> Outcome<()> {
        match core.image_data(op, self.state.components)? {
            (spec, ImageData::Ready(data)) => self.render(spec, &data),
            (_, ImageData::Pending) => Ok(()),
        }
    }

    pub fn render(&mut self, spec: ImageSpec, data: &[u8]) -> Outcome<()> {
        let pixels = spec.width.saturating_mul(spec.height);
        if spec.mask
            || spec.bits != 8
            || pixels == 0
            || pixels > MAX_PIXELS
            || data.len() < needed(&spec)
        {
            return Ok(());
        }
        let rgb: Vec<u8> = data
            .chunks_exact(spec.components.max(1))
            .take(pixels)
            .flat_map(|pixel| match *pixel {
                [gray] => [gray, gray, gray],
                [red, green, blue] => [red, green, blue],
                [cyan, magenta, yellow, black] => {
                    let unit = |value: u8| f64::from(value) / 255.0;
                    let color = Rgb::cmyk(unit(cyan), unit(magenta), unit(yellow), unit(black));
                    [color.red, color.green, color.blue]
                }
                _ => [0; 3],
            })
            .collect();
        let (Ok(width), Ok(height)) = (u32::try_from(spec.width), u32::try_from(spec.height))
        else {
            return Ok(());
        };
        let Ok(picture) = rgb_picture(width, height, rgb) else {
            return Ok(());
        };
        let placement = spec
            .matrix
            .inverse()
            .ok_or(Fault::Range)?
            .then(self.state.ctm);
        self.canvas
            .image(&picture.href, placement, picture.size)
            .map_err(|_| Fault::Limit)
    }
}
