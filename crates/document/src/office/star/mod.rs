mod edit;
mod encoding;
mod sda;
mod sdc;
mod sdw;
mod zone;

use crunch_core::BoxError;

use super::compound;

pub use sda::read as read_draw;
pub use sdc::{Cell, read as read_calc};
pub use sdw::read as read_writer;

fn stream(input: &[u8], names: &[&str]) -> Result<Vec<u8>, BoxError> {
    names
        .iter()
        .find_map(|name| compound::stream(input, name).ok())
        .ok_or_else(|| "the StarOffice document stream is missing".into())
}

fn decrypt(mut data: Vec<u8>, index: usize, plain: u8) -> Vec<u8> {
    let Some(&first) = data.get(index) else {
        return data;
    };
    if first != plain {
        let mask = first.rotate_left(4) ^ plain;
        for byte in &mut data {
            *byte = byte.rotate_left(4) ^ mask;
        }
    }
    data
}
