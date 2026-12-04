mod arithmetic;
mod data;
pub mod eps;
mod graphics;
mod interpreter;
mod op;
pub mod ps;
mod resources;
mod runtime;
mod scanner;
mod text;
mod value;

use crunch_core::BoxError;

use crate::geometry::{Matrix, Point};
use crate::svg::Rect;
use interpreter::Machine;

const BOUNDING_BOX: &str = "%%BoundingBox:";
const HIRES_BOUNDING_BOX: &str = "%%HiResBoundingBox:";

fn comment_box(source: &[u8], key: &str) -> Option<Rect> {
    let text = String::from_utf8_lossy(source);
    text.lines()
        .filter_map(|line| line.strip_prefix(key))
        .find_map(|rest| {
            let values: Vec<f64> = rest
                .split_whitespace()
                .map_while(|word| word.parse::<f64>().ok())
                .collect();
            match values.as_slice() {
                [left, bottom, right, top] => Some(Rect::spanning(
                    Point::new(*left, *bottom),
                    Point::new(*right, *top),
                ))
                .filter(Rect::has_area),
                _ => None,
            }
        })
}

pub fn bounding_box(source: &[u8]) -> Option<Rect> {
    comment_box(source, HIRES_BOUNDING_BOX).or_else(|| comment_box(source, BOUNDING_BOX))
}

pub fn render(source: &[u8], frame: Option<Rect>) -> Result<Vec<u8>, BoxError> {
    let device = frame.map_or(Matrix::scale(1.0, -1.0), |frame| {
        Matrix::new(1.0, 0.0, 0.0, -1.0, -frame.left, frame.bottom)
    });
    let view = frame
        .map(|frame| Rect::spanning(Point::default(), Point::new(frame.width(), frame.height())));
    let mut machine = Machine::new(source, device)?;
    machine.run()?;
    machine.finish(view)
}
