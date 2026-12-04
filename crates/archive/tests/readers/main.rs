mod alz;
mod dmg;
mod iso;
mod lzo;
mod rpm;
mod rz;

use crunch_archive::{Entries, unpack};
use crunch_testing::Format;

fn open(input: &[u8], format: Format) -> Entries {
    unpack(input, format).unwrap_or_else(|error| panic!("{format}: {error:?}"))
}

fn sizes(entries: &Entries) -> Vec<(String, usize)> {
    entries
        .iter()
        .map(|(name, content)| (name.to_owned(), content.len()))
        .collect()
}

fn contents(entries: &Entries) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|(name, content)| {
            (
                name.to_owned(),
                String::from_utf8_lossy(content).into_owned(),
            )
        })
        .collect()
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|&(name, text)| (name.to_owned(), text.to_owned()))
        .collect()
}

fn survives_damage(valid: &[u8], format: Format) {
    let step = (valid.len() / 97).max(1);
    for cut in (0..valid.len()).step_by(step) {
        let _ = unpack(valid.get(..cut).unwrap_or_default(), format);
        let mut flipped = valid.to_vec();
        if let Some(byte) = flipped.get_mut(cut) {
            *byte ^= 0x5A;
        }
        let _ = unpack(&flipped, format);
    }
}
