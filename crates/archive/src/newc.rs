use std::io::Read;

use cpio::newc::Reader;
use crunch_core::BoxError;

use super::config::MAX_ENTRIES;
use super::entries::Entries;

const FILE_TYPE_MASK: u32 = 0o170_000;
const REGULAR_FILE: u32 = 0o100_000;

pub fn read(mut input: &[u8]) -> Result<Entries, BoxError> {
    let mut entries = Entries::default();
    while entries.len() < MAX_ENTRIES {
        let mut reader = Reader::new(input)?;
        if reader.entry().is_trailer() {
            break;
        }
        let kind = reader.entry().mode() & FILE_TYPE_MASK;
        let name = reader.entry().name();
        let name = name.strip_prefix("./").unwrap_or(name).to_owned();
        let mut content = Vec::new();
        reader.read_to_end(&mut content)?;
        if kind == 0 || kind == REGULAR_FILE {
            entries.push(name, content);
        }
        input = reader.finish()?;
    }
    Ok(entries)
}
