use crunch_core::BoxError;
use crunch_iwork::Archive;

use super::legacy::{self, Layout};
use super::{legacy_xml, push_storage};

const LEGACY_INDEX: &str = "index.xml";
const DOCUMENT: u32 = 10000;
const DOCUMENT_BODY: u32 = 4;

pub fn read(input: &[u8]) -> Result<String, BoxError> {
    if let Some(xml) = legacy_xml(input, LEGACY_INDEX)? {
        return legacy::read(&xml, Layout::Pages);
    }
    let archive = Archive::open(input)?;
    let body = archive
        .of_kind(DOCUMENT)
        .find_map(|document| archive.message(document)?.reference(DOCUMENT_BODY))
        .ok_or("the Pages document has no body text")?;
    let mut markdown = String::new();
    push_storage(&archive, body, true, &mut markdown);
    Ok(markdown)
}
