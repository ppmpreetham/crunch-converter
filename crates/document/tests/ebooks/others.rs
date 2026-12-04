use std::io::{Cursor, Write};

use bzip2::Compression;
use bzip2::write::BzEncoder;
use crunch_testing::{Format, insta};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::build::{be32, be32s, le16, le32, le32s, le64, markdown, put, utf16, zlib};

fn tag(id: u8, contents: &[u8]) -> Vec<u8> {
    let mut tag = vec![id, 0xf5];
    tag.extend_from_slice(contents);
    tag
}

fn text_tag(text: &str) -> Vec<u8> {
    let encoded = utf16(text);
    let mut tag = tag(0xcc, &le16(encoded.len()));
    tag.extend(encoded);
    tag
}

fn lrf_object(id: usize, kind: usize, extra: &[u8], stream: Option<(usize, Vec<u8>)>) -> Vec<u8> {
    let mut start = le32(id).to_vec();
    start.extend_from_slice(&le16(kind));
    let mut object = tag(0x00, &start);
    object.extend_from_slice(extra);
    if let Some((flags, data)) = stream {
        object.extend(tag(0x54, &le16(flags)));
        object.extend(tag(0x04, &le32(data.len())));
        object.extend(tag(0x05, &[]));
        object.extend(data);
        object.extend(tag(0x06, &[]));
    }
    object.extend(tag(0x01, &[]));
    object
}

fn lrf() -> Vec<u8> {
    let mut first = tag(0xa1, &le32(0));
    first.extend(text_tag("Plain "));
    first.extend(tag(0x81, &[]));
    first.extend(text_tag("italic"));
    first.extend(tag(0x82, &[]));
    first.extend(tag(0xd2, &[]));
    first.extend(utf16("raw text & more"));
    first.extend(tag(0xa2, &[]));
    first.extend(tag(0xa1, &le32(0)));
    first.extend(text_tag("Second paragraph"));
    first.extend(tag(0xa2, &[]));
    let mut compressed = le32(first.len()).to_vec();
    compressed.extend(zlib(&first));
    let mut second = tag(0xa1, &le32(0));
    second.extend(text_tag("Scrambled block"));
    second.extend(tag(0xa2, &[]));
    let key = u8::try_from(second.len() % 0x30 + 0x0f).expect("key");
    let scrambled = second.iter().map(|byte| byte ^ key).collect();
    let mut pages = le16(1).to_vec();
    pages.extend_from_slice(&le32(20));
    let mut page = tag(0x03, &le32(30));
    page.extend(tag(0x03, &le32(31)));
    let objects = [
        (10, lrf_object(10, 1, &tag(0x5c, &pages), None)),
        (20, lrf_object(20, 2, &[], Some((0, page)))),
        (30, lrf_object(30, 6, &[], Some((0, tag(0x03, &le32(40)))))),
        (31, lrf_object(31, 6, &[], Some((0, tag(0x03, &le32(41)))))),
        (40, lrf_object(40, 0x0a, &[], Some((0x100, compressed)))),
        (41, lrf_object(41, 0x0a, &[], Some((0x200, scrambled)))),
    ];
    let mut file = b"L\0R\0F\0".to_vec();
    file.resize(0x58, 0);
    put(&mut file, 8, &le16(1000));
    put(&mut file, 0x0a, &le16(0x30));
    put(&mut file, 0x10, &le64(objects.len()));
    let mut index = Vec::new();
    for (id, object) in &objects {
        index.extend(le32s(&[*id, file.len(), object.len(), 0]));
        file.extend_from_slice(object);
    }
    let at = file.len();
    put(&mut file, 0x18, &le64(at));
    file.extend(index);
    file
}

#[test]
fn lrf_reads_text_blocks_in_page_order() {
    insta::assert_snapshot!(markdown(&lrf(), Format::Lrf));
}

fn rocket_book() -> Vec<u8> {
    let (first, second) = (
        zlib(b"<html><body><h1>Rocket</h1><p>First "),
        zlib(b"chunk joined.</p></body></html>"),
    );
    let mut index = le32(2).to_vec();
    index.extend(le32s(&[64, first.len(), second.len()]));
    index.extend(first);
    index.extend(second);
    let pages: [(&str, Vec<u8>, usize); 4] = [
        ("index.html", index, 8),
        ("notes.html", b"<p>Caf\xe9 notes</p>".to_vec(), 0),
        ("secret.html", b"<p>encrypted</p>".to_vec(), 2),
        ("cover.png", b"PNG".to_vec(), 0),
    ];
    let mut file = b"\xb0\x0c\xb0\x0c\x02\x00NUVO\x00\x00\x00\x00".to_vec();
    file.resize(0x128, 0);
    let mut toc = le32(pages.len()).to_vec();
    let mut offset = 0x128 + 4 + pages.len() * 44;
    for (name, data, flags) in &pages {
        let mut entry = name.as_bytes().to_vec();
        entry.resize(32, 0);
        entry.extend(le32s(&[data.len(), offset, *flags]));
        toc.extend(entry);
        offset += data.len();
    }
    put(&mut file, 24, &le32(0x128));
    file.extend(toc);
    for (_, data, _) in &pages {
        file.extend_from_slice(data);
    }
    let size = file.len();
    put(&mut file, 28, &le32(size));
    file
}

#[test]
fn rocket_book_inflates_html_pages() {
    insta::assert_snapshot!(markdown(&rocket_book(), Format::Rb));
}

#[test]
fn tcr_expands_the_dictionary() {
    let mut file = b"!!8-Bit!!".to_vec();
    (0..256).for_each(|code: usize| match code {
        0x80 => file.extend_from_slice(b"\x05Hello"),
        0x81 => file.extend_from_slice(b"\x06 world"),
        0..0x80 => file.extend_from_slice(&[1, u8::try_from(code).expect("code")]),
        _ => file.push(0),
    });
    file.extend_from_slice(&[
        0x80, 0x81, b'.', b'\n', b'\n', b'B', b'y', b'e', b' ', b'*', b'x', b'*', 0x90,
    ]);
    insta::assert_snapshot!(markdown(&file, Format::Tcr));
}

fn bambook() -> Vec<u8> {
    let toc = r#"<toc-snbf><head><chapters>1</chapters></head><body><chapter src="ch1.snbc">Chapter 1</chapter></body></toc-snbf>"#;
    let chapter = "<snbc><head><title><![CDATA[Chapter 1]]></title></head><body><text><![CDATA[First line]]></text><text><![CDATA[Second <line> \u{4e2d}]]></text><img>pic.png</img></body></snbc>";
    let files = [("snbf/toc.snbf", toc), ("snbc/ch1.snbc", chapter)];
    let mut table = Vec::new();
    let mut names = Vec::new();
    for (name, data) in files {
        table.extend(be32s(&[0x4100_0000, names.len(), data.len()]));
        names.extend_from_slice(name.as_bytes());
        names.push(0);
    }
    table.extend(names);
    let plain: Vec<u8> = files.iter().flat_map(|(_, data)| data.bytes()).collect();
    let mut encoder = BzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&plain).expect("compress");
    let block = encoder.finish().expect("compress");
    let compressed_table = zlib(&table);
    let mut file = b"SNBP000B".to_vec();
    file.extend(be32s(&[
        0x8000,
        0x00a3_a3a3,
        0,
        files.len(),
        table.len(),
        compressed_table.len(),
        0,
        plain.len(),
        0,
    ]));
    file.extend(compressed_table);
    let mut tail = be32(file.len()).to_vec();
    tail.resize(tail.len() + files.len() * 8, 0);
    file.extend(block);
    let tail_offset = file.len();
    let compressed_tail = zlib(&tail);
    file.extend_from_slice(&compressed_tail);
    file.extend_from_slice(&be32(compressed_tail.len()));
    file.extend_from_slice(&be32(tail_offset));
    file.extend_from_slice(b"SNBP000B");
    file
}

#[test]
fn snb_reads_bzip2_chapters() {
    insta::assert_snapshot!(markdown(&bambook(), Format::Snb));
}

fn open_ebook() -> Vec<u8> {
    let opf = r#"<?xml version="1.0"?><package unique-identifier="id"><manifest><item id="one" href="text/one.html" media-type="text/x-oeb1-document"/><item id="two" href="text/two%20words.html#start" media-type="text/x-oeb1-document"/></manifest><spine><itemref idref="two"/><itemref idref="one"/></spine></package>"#;
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in [
        ("book/content.opf", opf),
        (
            "book/text/one.html",
            "<html><body><p>Second in spine.</p></body></html>",
        ),
        (
            "book/text/two words.html",
            "<html><body><h2>Open eBook</h2><p>First in spine.</p></body></html>",
        ),
    ] {
        writer
            .start_file(name, SimpleFileOptions::default())
            .expect("zip");
        writer.write_all(data.as_bytes()).expect("zip");
    }
    writer.finish().expect("zip").into_inner()
}

#[test]
fn oeb_follows_the_spine() {
    insta::assert_snapshot!(markdown(&open_ebook(), Format::Oeb));
}
