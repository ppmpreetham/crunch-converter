use crunch_testing::{Format, insta};

use super::build::{be16, be32, be32s, markdown, palm_database, put, zlib};

fn palm_doc_header(compression: usize, records: usize) -> Vec<u8> {
    let mut header = vec![0; 16];
    put(&mut header, 0, &be16(compression));
    put(&mut header, 8, &be16(records));
    header
}

#[test]
fn palm_doc_expands_lz77_matches() {
    let mut text = b"Hello".to_vec();
    text.extend_from_slice(&[0xc8, 0x80, 0x31]);
    text.extend_from_slice(b"\n\n\x04caf\xe9 au lait");
    let book = palm_database(*b"TEXtREAd", &[palm_doc_header(2, 1), text]);
    insta::assert_snapshot!(markdown(&book, Format::Pdb));
}

#[test]
fn ztxt_inflates_across_records() {
    let stream = zlib(b"First paragraph of zTXT.\n\nSecond *paragraph*.");
    let (first, second) = stream.split_at(stream.len() / 2);
    let mut header = vec![0; 20];
    put(&mut header, 0, &be16(0x0128));
    put(&mut header, 2, &be16(2));
    header[18] = 1;
    let book = palm_database(*b"zTXTGPlm", &[header, first.to_vec(), second.to_vec()]);
    insta::assert_snapshot!(markdown(&book, Format::Pdb));
}

#[test]
fn ereader_reads_pml_and_footnotes() {
    let mut header = vec![0; 132];
    put(&mut header, 0, &be16(10));
    put(&mut header, 12, &be16(2));
    put(&mut header, 28, &be16(2));
    put(&mut header, 48, &be16(2));
    let pml = br#"\xChapter One\x
\pIt was a \bdark\b and \istormy\i night\Fn="1"1\Fn.
Caf\a233 and \U00e9t\U00e9
"#;
    let records = [
        header,
        zlib(pml),
        b"1\0".to_vec(),
        zlib(br"A \ufootnote\u."),
    ];
    insta::assert_snapshot!(markdown(
        &palm_database(*b"PNRdPPrs", &records),
        Format::Pdb
    ));
}

#[test]
fn makebook_ereader_unmasks_text() {
    let mut header = vec![0; 202];
    put(&mut header, 0, &be16(4));
    put(&mut header, 8, &be16(2));
    let text: Vec<u8> = br"\X0Masked\X0
Plain words."
        .iter()
        .map(|byte| byte ^ 0xa5)
        .collect();
    insta::assert_snapshot!(markdown(
        &palm_database(*b"PNRdPPrs", &[header, text]),
        Format::Pdb
    ));
}

#[test]
fn drm_ereader_is_rejected() {
    let mut header = vec![0; 132];
    put(&mut header, 0, &be16(260));
    insta::assert_snapshot!(markdown(
        &palm_database(*b"PNRdPPrs", &[header]),
        Format::Pdb
    ));
}

#[test]
fn unknown_palm_database_is_rejected() {
    insta::assert_snapshot!(markdown(
        &palm_database(*b"DataPlkr", &[vec![0; 16]]),
        Format::Pdb
    ));
}

#[test]
fn palm_markup_becomes_markdown() {
    let pml = r#"\v hidden comment \v\X1Section\X1
\c\bCentered\b\c
\Sp2\Sp and \Sb3\Sb, \oold\o \\ path
\w="50%"
\m="cover.png"<footnote id="1">Note text</footnote>
"#;
    insta::assert_snapshot!(markdown(pml.as_bytes(), Format::Pml));
}

fn index_header(entries: usize, tags: &[[u8; 4]], control_bytes: usize) -> Vec<u8> {
    let mut header = vec![0; 192];
    put(&mut header, 0, b"INDX");
    put(&mut header, 24, &be32(entries));
    put(&mut header, 180, &be32(192));
    header.extend_from_slice(b"TAGX");
    header.extend_from_slice(&be32(12 + tags.len() * 4));
    header.extend_from_slice(&be32(control_bytes));
    for tag in tags {
        header.extend_from_slice(tag);
    }
    header
}

fn index_record(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut record = vec![0; 192];
    put(&mut record, 0, b"INDX");
    let mut positions = Vec::new();
    for (name, body) in entries {
        positions.push(record.len());
        record.push(u8::try_from(name.len()).expect("name"));
        record.extend_from_slice(name.as_bytes());
        record.extend_from_slice(body);
    }
    let table = record.len();
    put(&mut record, 20, &be32(table));
    put(&mut record, 24, &be32(entries.len()));
    record.extend_from_slice(b"IDXT");
    for &position in &positions {
        record.extend_from_slice(&be16(position));
    }
    record
}

fn kindle(encryption: usize) -> Vec<u8> {
    let skeleton = b"<html><head><title>t</title></head><body></body></html>";
    let fragment = b"<h1>Kindle</h1><p>Hello <b>KF8</b> world.</p>";
    let insert = skeleton.len() - b"</body></html>".len();
    let mut text = skeleton.to_vec();
    text.extend_from_slice(fragment);
    let flow = text.len();
    text.extend_from_slice(b"p { margin: 0 }");
    let mut header = vec![0; 0x108];
    put(&mut header, 0, &be16(1));
    put(&mut header, 8, &be16(1));
    put(&mut header, 12, &be16(encryption));
    put(&mut header, 16, b"MOBI");
    put(&mut header, 20, &be32(0xe8));
    put(&mut header, 28, &be32(65_001));
    put(&mut header, 0x68, &be32(8));
    put(&mut header, 0xc0, &be32(2));
    put(&mut header, 0xc4, &be32(2));
    put(&mut header, 0xf8, &be32(5));
    put(&mut header, 0xfc, &be32(3));
    let mut fdst = b"FDST".to_vec();
    fdst.extend(be32s(&[12, 2, 0, flow, flow, text.len()]));
    let byte = |value: usize| 0x80 | u8::try_from(value).expect("small");
    let skeleton_entry = [0x03, byte(1), byte(0), byte(skeleton.len())];
    let fragment_entry = [0x01, byte(skeleton.len()), byte(fragment.len())];
    palm_database(
        *b"BOOKMOBI",
        &[
            header,
            text,
            fdst,
            index_header(1, &[[1, 1, 1, 0], [6, 2, 2, 0], [0, 0, 0, 1]], 1),
            index_record(&[("SKEL0000000000", &skeleton_entry)]),
            index_header(1, &[[6, 2, 1, 0], [0, 0, 0, 1]], 1),
            index_record(&[(&insert.to_string(), &fragment_entry)]),
        ],
    )
}

#[test]
fn azw3_reassembles_skeleton_and_fragments() {
    insta::assert_snapshot!(markdown(&kindle(0), Format::Azw3));
}

#[test]
fn drm_azw3_is_rejected() {
    insta::assert_snapshot!(markdown(&kindle(2), Format::Azw3));
}
