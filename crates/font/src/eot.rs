use crunch_core::BoxError;
use ttf_parser::{Face, Tag, name_id};

use super::config::{
    EOT_COMPRESSED, EOT_DEFAULT_CHARSET, EOT_MAGIC, EOT_VERSION, EOT_XOR_ENCRYPTED, EOT_XOR_KEY,
};

const NAMES: [u16; 4] = [
    name_id::FAMILY,
    name_id::SUBFAMILY,
    name_id::VERSION,
    name_id::FULL_NAME,
];

pub fn read(eot: &[u8]) -> Result<Vec<u8>, BoxError> {
    let word = |offset: usize| {
        field(eot, offset)
            .map(u32::from_le_bytes)
            .ok_or("the eot header is truncated")
    };
    let (total, size, flags) = (word(0)?, word(4)?, word(12)?);
    if flags & EOT_COMPRESSED != 0 {
        return Err("compressed eot fonts are not supported".into());
    }
    let data = eot
        .get(usize::try_from(total - size.min(total))?..usize::try_from(total)?)
        .ok_or("the eot font data is truncated")?;
    Ok(if flags & EOT_XOR_ENCRYPTED == 0 {
        data.to_vec()
    } else {
        data.iter().map(|byte| byte ^ EOT_XOR_KEY).collect()
    })
}

pub fn write(sfnt: &[u8]) -> Result<Vec<u8>, BoxError> {
    let face = Face::parse(sfnt, 0)?;
    let table = |tag: &[u8; 4]| {
        face.raw_face()
            .table(Tag::from_bytes(tag))
            .unwrap_or_default()
    };
    let (os2, head) = (table(b"OS/2"), table(b"head"));
    let be32 = |bytes: &[u8], offset| field(bytes, offset).map_or(0, u32::from_be_bytes);
    let be16 = |offset| field(os2, offset).map_or(0, u16::from_be_bytes);
    let mut header = Vec::new();
    header.extend_from_slice(&u32::try_from(sfnt.len())?.to_le_bytes());
    header.extend_from_slice(&EOT_VERSION.to_le_bytes());
    header.extend_from_slice(&0u32.to_le_bytes());
    header.extend_from_slice(&field::<10>(os2, 32).unwrap_or_default());
    header.push(EOT_DEFAULT_CHARSET);
    header.push(u8::from(be16(62) & 1 == 1));
    header.extend_from_slice(&u32::from(be16(4)).to_le_bytes());
    header.extend_from_slice(&be16(8).to_le_bytes());
    header.extend_from_slice(&EOT_MAGIC.to_le_bytes());
    header.extend(
        [42, 46, 50, 54, 78, 82]
            .into_iter()
            .flat_map(|offset| be32(os2, offset).to_le_bytes()),
    );
    header.extend_from_slice(&be32(head, 8).to_le_bytes());
    header.extend_from_slice(&[0; 16]);
    NAMES
        .into_iter()
        .try_for_each(|id| -> Result<(), BoxError> {
            let name: Vec<u8> = face
                .names()
                .into_iter()
                .find(|name| name.name_id == id && name.is_unicode())
                .and_then(|name| name.to_string())
                .unwrap_or_default()
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect();
            header.extend_from_slice(&[0, 0]);
            header.extend_from_slice(&u16::try_from(name.len())?.to_le_bytes());
            header.extend_from_slice(&name);
            Ok(())
        })?;
    let total = u32::try_from(header.len() + 4 + sfnt.len())?;
    Ok(total
        .to_le_bytes()
        .into_iter()
        .chain(header)
        .chain(sfnt.iter().copied())
        .collect())
}

fn field<const N: usize>(bytes: &[u8], offset: usize) -> Option<[u8; N]> {
    bytes.get(offset..offset + N)?.try_into().ok()
}
