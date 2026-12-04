use crunch_core::BoxError;

use super::graphics::Graphics;
use super::op::{Op, PaintOp};
use super::runtime::{Core, Work};
use super::value::Outcome;
use crate::geometry::Matrix;
use crate::svg::Rect;

pub struct Machine<'a> {
    core: Core<'a>,
    graphics: Graphics,
}

impl<'a> Machine<'a> {
    pub fn new(source: &'a [u8], device: Matrix) -> Result<Self, BoxError> {
        Ok(Self {
            core: Core::new(source).map_err(|fault| fault.to_string())?,
            graphics: Graphics::new(device),
        })
    }

    pub fn run(&mut self) -> Result<(), BoxError> {
        let Self { core, graphics } = self;
        core.start();
        while core.running() {
            core.tick()?;
            let result = match core.step() {
                Ok(()) => core.drain(|core, work| dispatch(core, graphics, work))?,
                Err(fault) => Err(fault),
            };
            if let Err(fault) = result {
                core.raise(fault);
            }
        }
        Ok(())
    }

    pub fn finish(self, view: Option<Rect>) -> Result<Vec<u8>, BoxError> {
        if self.graphics.is_empty()
            && let Some(failure) = self.core.failure()
        {
            return Err(failure.into());
        }
        self.graphics.finish(view)
    }
}

fn dispatch(core: &mut Core<'_>, graphics: &mut Graphics, work: Work) -> Outcome<()> {
    let op = match work {
        Work::Render(spec, data) => return graphics.render(spec, &data),
        Work::Operator(op) => op,
    };
    match op {
        Op::Control(op) => core.control(op),
        Op::Stack(op) => core.stack(op),
        Op::Math(op) => core.math(op),
        Op::Logic(op) => core.logic(op),
        Op::Data(op) => core.data(op),
        Op::Dict(op) => core.dictionary(op),
        Op::File(op) => core.file(op),
        Op::Nop(count) => core.discard(count),
        Op::State(op) => graphics.state(core, op),
        Op::Matrix(op) => graphics.matrix(core, op),
        Op::Path(op) => graphics.path(core, op),
        Op::Text(op) => graphics.text(core, op),
        Op::Paint(PaintOp::ShowPage) => {
            core.end_page();
            Ok(())
        }
        Op::Paint(op @ (PaintOp::Image | PaintOp::ImageMask | PaintOp::ColorImage)) => {
            graphics.image(core, op)
        }
        Op::Paint(op) => graphics.paint(core, op),
    }
}
