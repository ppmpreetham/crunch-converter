use std::io::{Cursor, Write};

use cfb::CompoundFile;
use crunch_testing::{Format, insta};

fn markdown(input: &[u8], from: Format) -> String {
    crunch_document::convert(input, from, Format::Markdown).map_or_else(
        |error| format!("error: {error}"),
        |markdown| String::from_utf8_lossy(&markdown).into_owned(),
    )
}

fn header(major: u8, document: u32) -> Vec<u8> {
    let mut bytes = vec![0xff, b'W', b'P', b'C'];
    bytes.extend(document.to_le_bytes());
    bytes.extend([1, 0x0a, major, 1, 0, 0, 16, 0]);
    bytes
}

fn five_group(code: u8, data: &[u8]) -> Vec<u8> {
    let length = u16::try_from(data.len() + 4).unwrap();
    let mut group = vec![code, 1];
    group.extend(length.to_le_bytes());
    group.extend(data);
    group.extend(length.to_le_bytes());
    group.extend([1, code]);
    group
}

fn six_group(code: u8, sub: u8, prefix: Option<u16>) -> Vec<u8> {
    let mut group = vec![code, sub, 0, 0];
    match prefix {
        Some(id) => {
            group.extend([0x80, 1]);
            group.extend(id.to_le_bytes());
        }
        None => group.push(0),
    }
    group.extend([0, 0]);
    let size = u16::try_from(group.len() + 3).unwrap();
    group.splice(2..4, size.to_le_bytes());
    group.extend(size.to_le_bytes());
    group.push(code);
    group
}

#[test]
fn word_perfect_5_keeps_text_tabs_and_extended_characters() {
    let mut file = header(0, 16);
    file.extend(b"Hello there\x0a");
    file.extend([0xc1, 0, 0, 0, 0, 0, 0, 0, 0xc1]);
    file.extend(b"Caf");
    file.extend([0xc0, 41, 1, 0xc0]);
    file.extend(five_group(0xd5, b"HEADER TEXT"));
    file.extend(b" soft\x0dwrap\x0a\x0aLast");
    insta::assert_snapshot!(markdown(&file, Format::Wpd));
}

#[test]
fn word_perfect_6_finds_headings_and_hides_undone_text() {
    let mut file = header(2, 64);
    file[14..16].copy_from_slice(&16_u16.to_le_bytes());
    file.resize(16, 0);
    file.extend([2, 0, 2, 0]);
    file.resize(30, 0);
    file.extend([0, 0x30, 1, 0, 0, 0]);
    file.extend(9_u32.to_le_bytes());
    file.extend(44_u32.to_le_bytes());
    file.extend(b"Heading 2");
    file.resize(64, 0);
    file.extend(six_group(0xdd, 0x04, Some(1)));
    file.extend(b"1.");
    file.extend(six_group(0xdd, 0x07, None));
    file.extend(b"Overview");
    file.extend(six_group(0xdd, 0x08, None));
    file.push(0xcc);
    file.extend(six_group(0xdd, 0x09, None));
    file.extend(b"Body\x80text");
    file.extend([0xf0, 32, 4, 0xf0]);
    file.extend(b"quoted");
    file.extend([0xf0, 31, 4, 0xf0]);
    file.extend(six_group(0xe0, 0x10, None));
    file.extend(b"tab");
    file.extend([0xf1, 0, 0, 0, 0xf1]);
    file.extend(b"GONE");
    file.extend([0xf1, 1, 0, 0, 0xf1, 0x80, 0x01]);
    file.extend(six_group(0xd0, 0x04, None));
    file.extend(b"Done");
    insta::assert_snapshot!(markdown(&file, Format::Wpd));
}

#[test]
fn word_perfect_4_skips_function_groups() {
    let mut file = b"Old\x0dstyle\x09text\x0a".to_vec();
    file.extend([0xc3, 1, 2, 3, 0xc3]);
    file.extend(b"Gr");
    file.extend([0xe1, 0x81, 0xe1]);
    file.extend(b"n");
    file.extend([0xd1, b'h', b'i', b'd', b'e', 0xff, 0xd1]);
    file.extend(b"\x0aEnd");
    insta::assert_snapshot!(markdown(&file, Format::Wpd));
}

#[test]
fn encrypted_word_perfect_is_rejected() {
    let mut file = header(0, 16);
    file[12] = 1;
    insta::assert_snapshot!(markdown(&file, Format::Wpd));
}

fn publisher() -> Vec<u8> {
    let stories = ["Front page\rHeadline story\r", "Second\u{b}box\twith tab\r"];
    let text: Vec<u8> = stories
        .iter()
        .flat_map(|story| story.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut strings = vec![2, 0, 0, 0, 4, 0, 0, 0];
    for story in stories {
        strings.extend(
            u32::try_from(story.encode_utf16().count())
                .unwrap()
                .to_le_bytes(),
        );
    }
    let strings_at = 0x18 + 8 + 2 * 24;
    let text_at = strings_at + strings.len();
    let mut contents = vec![0; 0x18];
    contents.extend([0, 0, 2, 0, 0xff, 0xff, 0xff, 0xff]);
    for (name, offset, length) in [
        (b"STRS", strings_at, strings.len()),
        (b"TEXT", text_at, text.len()),
    ] {
        contents.extend([0x18, 0]);
        contents.extend(name);
        contents.extend([0, 0, 1, 0, 0, 0]);
        contents.extend(name);
        contents.extend(u32::try_from(offset).unwrap().to_le_bytes());
        contents.extend(u32::try_from(length).unwrap().to_le_bytes());
    }
    contents.extend(strings);
    contents.extend(text);
    let mut file = CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    file.create_storage_all("/Quill/QuillSub").unwrap();
    file.create_stream("/Quill/QuillSub/CONTENTS")
        .unwrap()
        .write_all(&contents)
        .unwrap();
    file.flush().unwrap();
    file.into_inner().into_inner()
}

#[test]
fn publisher_stories_become_paragraphs() {
    insta::assert_snapshot!(markdown(&publisher(), Format::Pub));
}

#[test]
fn word_pro_stories_keep_body_text() {
    insta::assert_snapshot!(markdown(
        include_bytes!("fixtures/wordpro.lwp"),
        Format::Lwp
    ));
}

#[test]
fn word_pro_tables_follow_the_body() {
    insta::assert_snapshot!(markdown(include_bytes!("fixtures/table.lwp"), Format::Lwp));
}

#[test]
fn word_pro_rejects_other_files() {
    insta::assert_snapshot!(markdown(b"not a word pro file", Format::Lwp));
}
