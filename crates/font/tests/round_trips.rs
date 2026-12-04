use crunch_core::Format;
use crunch_font::convert;
use ttf_parser::{Face, name_id};

const FONT: &[u8] = include_bytes!("fixtures/FiraMono-subset.ttf");

fn summary(sfnt: &[u8]) -> Option<(u16, String)> {
    let face = Face::parse(sfnt, 0).ok()?;
    let family = face
        .names()
        .into_iter()
        .find(|name| name.name_id == name_id::FAMILY && name.is_unicode())?
        .to_string()?;
    Some((face.number_of_glyphs(), family))
}

fn round_trip(through: Format) -> Option<(u16, String)> {
    convert(FONT, Format::Ttf, through)
        .and_then(|packed| convert(&packed, through, Format::Ttf))
        .ok()
        .and_then(|sfnt| summary(&sfnt))
}

#[test]
fn web_fonts_keep_glyphs_and_names() {
    let expected = summary(FONT);
    assert!(expected.is_some());
    for format in [Format::Woff, Format::Woff2, Format::Eot] {
        assert_eq!(round_trip(format), expected, "{format}");
    }
}

#[test]
fn woff_is_smaller_than_the_source() {
    let woff = convert(FONT, Format::Ttf, Format::Woff).map(|bytes| bytes.len());
    assert!(woff.is_ok_and(|size| size < FONT.len()));
}

#[test]
fn eot_keeps_the_font_bytes() {
    let restored = convert(FONT, Format::Ttf, Format::Eot)
        .and_then(|eot| convert(&eot, Format::Eot, Format::Ttf));
    assert_eq!(restored.ok().as_deref(), Some(FONT));
}
