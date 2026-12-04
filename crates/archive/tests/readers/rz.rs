use std::io::Write;

use bzip2::write::BzEncoder;
use crunch_archive::unpack;
use crunch_testing::Format;

use super::{contents, open, pairs, survives_damage};

const STORED: u8 = 3;
const BZIP2: u8 = 4;
const HEAD: usize = 13;

enum Op<'a> {
    Literal(&'a [u8]),
    Match(u16, u32),
}

fn crc(data: &[u8]) -> u32 {
    data.iter().fold(0, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |value, _| {
            if value & 1 == 0 {
                value >> 1
            } else {
                (value >> 1) ^ 0xEDB8_8320
            }
        })
    })
}

fn head(kind: u8, packed: usize, unpacked: usize, next: usize) -> Vec<u8> {
    let mut head = vec![kind];
    for field in [packed, unpacked, next] {
        head.extend_from_slice(&u32::try_from(field).unwrap_or_default().to_le_bytes());
    }
    head
}

fn block(data: &[u8], compress: bool) -> (u8, Vec<u8>) {
    if !compress {
        return (STORED, data.to_vec());
    }
    let mut encoder = BzEncoder::new(Vec::new(), bzip2::Compression::default());
    encoder.write_all(data).unwrap_or_default();
    (BZIP2, encoder.finish().unwrap_or_default())
}

fn chunk(ops: &[Op], produced: &[u8], compress: bool, blank: bool) -> Vec<u8> {
    let mut control = Vec::new();
    let mut literals = Vec::new();
    for op in ops {
        match *op {
            Op::Literal(text) => {
                control.push(0);
                control.extend_from_slice(
                    &u16::try_from(text.len()).unwrap_or_default().to_le_bytes(),
                );
                literals.extend_from_slice(text);
            }
            Op::Match(length, offset) => {
                control.push(1);
                control.extend_from_slice(&length.to_le_bytes());
                control.extend_from_slice(&offset.to_le_bytes());
            }
        }
    }
    control.extend_from_slice(&[0, 0, 0]);
    control.extend_from_slice(&crc(produced).to_le_bytes());
    let (control_kind, control_data) = block(&control, false);
    let (literal_kind, literal_data) = block(&literals, compress);
    let second = 2 * HEAD + HEAD + control_data.len();
    let mut out = if blank {
        head(STORED, 0, 0, 0)
    } else {
        Vec::new()
    };
    out.extend(head(STORED, 0, 0, 2 * HEAD));
    out.extend(head(STORED, 0, 0, second));
    out.extend(head(control_kind, control_data.len(), control.len(), 0));
    out.extend(control_data);
    out.extend(head(literal_kind, literal_data.len(), literals.len(), 0));
    out.extend(literal_data);
    out
}

fn file(size: usize, chunks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"RZIP\x02\x01".to_vec();
    out.extend_from_slice(&u32::try_from(size).unwrap_or_default().to_be_bytes());
    out.resize(24, 0);
    for chunk in chunks {
        out.extend_from_slice(chunk);
    }
    out
}

fn sample() -> Vec<u8> {
    let first = b"hello hello hello world";
    let second = b"!world!";
    file(
        first.len() + second.len(),
        &[
            chunk(
                &[
                    Op::Literal(b"hello "),
                    Op::Match(12, 6),
                    Op::Literal(b"world"),
                ],
                first,
                false,
                false,
            ),
            chunk(
                &[Op::Literal(b"!"), Op::Match(5, 6), Op::Literal(b"!")],
                second,
                true,
                true,
            ),
        ],
    )
}

#[test]
fn literals_and_matches_rebuild_the_file() {
    let entries = open(&sample(), Format::Rz);
    assert_eq!(
        contents(&entries),
        pairs(&[("file", "hello hello hello world!world!")])
    );
}

#[test]
fn checksum_mismatches_are_reported() {
    let bad = file(
        5,
        &[chunk(&[Op::Literal(b"hello")], b"jello", false, false)],
    );
    assert!(unpack(&bad, Format::Rz).is_err());
}

#[test]
fn damaged_files_do_not_panic() {
    survives_damage(&sample(), Format::Rz);
}
