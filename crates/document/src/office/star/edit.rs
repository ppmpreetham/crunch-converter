use crunch_core::BoxError;

use super::encoding::Encoding;
use super::zone::Zone;
use crate::config::MAX_PARTS;

const OLD_OBJECT: u16 = 0x22;
const OBJECT: u16 = 0x31;
const POOL_TAGS: [u16; 2] = [0x1111, 0xbbbb];
const POOL_NEW: u8 = 2;
const POOL_MARKER: u16 = 0xffff;
const POOL_RECORD: usize = 1;
const POOL_ATTRIBUTES: u16 = 0x3333;
const POOL_END: u16 = 0xeeee;
const OWN_SURROGATE: u16 = 0xffff;
const PLACEHOLDER: u8 = 0xff;
const TABS: [u16; 2] = [4019, 4034];
const LINE_BREAKS: [u16; 2] = [4020, 4035];
const FEATURES: [(u16, u16); 2] = [(4019, 4022), (4034, 4037)];

struct Feature {
    which: u16,
    start: u16,
    end: u16,
}

pub fn paragraphs(zone: &mut Zone<'_>, default: Encoding) -> Result<Vec<String>, BoxError> {
    let start = zone.position();
    let which = zone.u16()?;
    let end = start + 6 + zone.u32()?;
    if which != OLD_OBJECT && which != OBJECT {
        return Err("the edit text object is not recognized".into());
    }
    let mut own_pool = true;
    if which == OBJECT {
        zone.u16()?;
        own_pool = zone.u8()? != 0;
    }
    if own_pool {
        skip_pool(zone)?;
    }
    let (encoding, count) = if which == OBJECT {
        let charset = zone.u16()?;
        let encoding = if charset >= 1 {
            Encoding::from_id(charset)
        } else {
            default
        };
        (encoding, usize::from(zone.u16()?))
    } else {
        (default, zone.u32()?)
    };
    let paragraphs = (0..count.min(MAX_PARTS))
        .map(|_| paragraph(zone, which, encoding))
        .collect::<Result<Vec<_>, BoxError>>()?;
    zone.seek(end)?;
    Ok(paragraphs)
}

fn paragraph(zone: &mut Zone<'_>, which: u16, encoding: Encoding) -> Result<String, BoxError> {
    let text = zone.raw_string()?;
    zone.raw_string()?;
    zone.u16()?;
    skip_items(zone)?;
    let count = if which == OLD_OBJECT {
        zone.u32()?
    } else {
        usize::from(zone.u16()?)
    };
    let features = (0..count)
        .map(|_| {
            let which = zone.u16()?;
            zone.u16()?;
            Ok(Feature {
                which,
                start: zone.u16()?,
                end: zone.u16()?,
            })
        })
        .collect::<Result<Vec<_>, BoxError>>()?;
    Ok(decode(text, &features, encoding))
}

fn skip_items(zone: &mut Zone<'_>) -> Result<(), BoxError> {
    (0..zone.u16()?).try_for_each(|_| {
        let which = zone.u16()?;
        zone.u16()?;
        if which == 0 {
            return zone.skip(2);
        }
        if zone.u16()? == OWN_SURROGATE {
            zone.u16()?;
            let length = zone.u32()?;
            zone.skip(length)?;
        }
        Ok(())
    })
}

fn skip_pool(zone: &mut Zone<'_>) -> Result<(), BoxError> {
    if !POOL_TAGS.contains(&zone.u16()?) {
        return Err("the edit text item pool is not recognized".into());
    }
    let major = zone.u8()?;
    let minor = zone.u8()?;
    if major == POOL_NEW {
        if zone.u16()? != POOL_MARKER {
            return Err("the edit text item pool is malformed".into());
        }
        zone.skip(4)?;
        let header = zone.u32()?;
        if header & 0xff != POOL_RECORD {
            return Err("the edit text item pool record is malformed".into());
        }
        return zone.skip(header >> 8);
    }
    if minor >= 2 {
        zone.skip(2)?;
    }
    zone.raw_string()?;
    let attributes = zone.u32()?;
    zone.skip(attributes)?;
    if zone.u16()? != POOL_ATTRIBUTES {
        return Err("the edit text item pool is malformed".into());
    }
    let table = zone.u32()?;
    zone.skip(table)?;
    if zone.u16()? != POOL_END || zone.u16()? != POOL_END {
        return Err("the edit text item pool is malformed".into());
    }
    Ok(())
}

fn decode(text: &[u8], features: &[Feature], encoding: Encoding) -> String {
    let mut output = String::new();
    let mut segment = 0;
    text.iter().enumerate().for_each(|(index, &byte)| {
        let feature = (byte == PLACEHOLDER)
            .then(|| {
                features.iter().find(|feature| {
                    usize::from(feature.start) == index
                        && feature.end == feature.start + 1
                        && FEATURES
                            .iter()
                            .any(|&(first, last)| (first..=last).contains(&feature.which))
                })
            })
            .flatten();
        if let Some(feature) = feature {
            output.push_str(&encoding.decode(text.get(segment..index).unwrap_or_default()));
            segment = index + 1;
            if TABS.contains(&feature.which) {
                output.push('\t');
            } else if LINE_BREAKS.contains(&feature.which) {
                output.push('\n');
            }
        }
    });
    output.push_str(&encoding.decode(text.get(segment..).unwrap_or_default()));
    output
}
