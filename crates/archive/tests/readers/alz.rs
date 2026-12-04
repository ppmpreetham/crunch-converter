use std::io::Write;

use crunch_archive::unpack;
use crunch_testing::Format;
use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};

use super::{contents, open, pairs, survives_damage};

const FILE: u8 = 0x20;
const DIRECTORY: u8 = 0x10;
const STORED: u8 = 0;
const BZIP2: u8 = 1;
const DEFLATE: u8 = 2;

struct Item<'a> {
    name: &'a str,
    attributes: u8,
    width: usize,
    method: u8,
    content: &'a [u8],
}

fn local(item: &Item) -> Vec<u8> {
    let packed = if item.method == DEFLATE {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(item.content).unwrap_or_default();
        encoder.finish().unwrap_or_default()
    } else {
        item.content.to_vec()
    };
    let mut crc = Crc::new();
    crc.update(item.content);
    let mut record = b"BLZ\x01".to_vec();
    record.extend_from_slice(
        &u16::try_from(item.name.len())
            .unwrap_or_default()
            .to_le_bytes(),
    );
    record.push(item.attributes);
    record.extend_from_slice(&[0; 4]);
    record.push(u8::try_from(item.width * 16).unwrap_or_default());
    record.push(0);
    if item.width > 0 {
        record.extend_from_slice(&[item.method, 0]);
        record.extend_from_slice(&crc.sum().to_le_bytes());
        for size in [packed.len(), item.content.len()] {
            let bytes = u64::try_from(size).unwrap_or_default().to_le_bytes();
            record.extend_from_slice(bytes.get(..item.width).unwrap_or_default());
        }
    }
    record.extend_from_slice(item.name.as_bytes());
    record.extend(packed);
    record
}

fn archive(items: &[Item]) -> Vec<u8> {
    let mut archive = b"ALZ\x01\x0a\0\0\0".to_vec();
    for item in items {
        archive.extend(local(item));
    }
    archive.extend_from_slice(b"CLZ\x01");
    archive.extend_from_slice(&[0; 12]);
    archive.extend_from_slice(b"CLZ\x02");
    archive
}

fn item<'a>(name: &'a str, width: usize, method: u8, content: &'a [u8]) -> Item<'a> {
    Item {
        name,
        attributes: FILE,
        width,
        method,
        content,
    }
}

fn sample() -> Vec<u8> {
    archive(&[
        Item {
            attributes: DIRECTORY,
            ..item("docs\\", 0, STORED, b"")
        },
        item(r"docs\stored.txt", 1, STORED, b"stored text"),
        item("deflated.txt", 4, DEFLATE, &b"deflate me ".repeat(40)),
        item("wide.txt", 8, STORED, b"eight byte sizes"),
    ])
}

#[test]
fn stored_and_deflated_entries_unpack() {
    let entries = open(&sample(), Format::Alz);
    let deflated = "deflate me ".repeat(40);
    assert_eq!(
        contents(&entries),
        pairs(&[
            ("docs/stored.txt", "stored text"),
            ("deflated.txt", &deflated),
            ("wide.txt", "eight byte sizes"),
        ])
    );
}

#[test]
fn bzip2_entries_are_reported() {
    let archive = archive(&[item("a.txt", 4, BZIP2, b"abc")]);
    assert!(unpack(&archive, Format::Alz).is_err());
}

#[test]
fn corrupt_checksums_are_reported() {
    let mut archive = archive(&[item("a.txt", 4, STORED, b"abc")]);
    if let Some(byte) = archive.iter_mut().rev().nth(20) {
        *byte ^= 1;
    }
    assert!(unpack(&archive, Format::Alz).is_err());
}

#[test]
fn damaged_archives_do_not_panic() {
    survives_damage(&sample(), Format::Alz);
}
