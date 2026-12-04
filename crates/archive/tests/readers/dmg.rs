use std::io::Write;

use bzip2::write::BzEncoder;
use crunch_archive::unpack;
use crunch_testing::Format;
use flate2::Compression;
use flate2::write::ZlibEncoder;

use super::{open, sizes, survives_damage};

const SECTOR: usize = 512;
const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const ADC: &[u8] = &[0x82, b'a', b'b', b'c', 0x0C, 0x02, 0x40, 0x00, 0x08];

struct Chunk {
    kind: u32,
    sectors: u64,
    packed: Vec<u8>,
}

fn base64(data: &[u8]) -> String {
    data.chunks(3)
        .flat_map(|group| {
            let mut padded = [0; 3];
            padded
                .iter_mut()
                .zip(group)
                .for_each(|(slot, &byte)| *slot = byte);
            let bits = u32::from_be_bytes([0, padded[0], padded[1], padded[2]]);
            (0..4).map(move |slot| {
                if slot <= group.len() {
                    char::from(
                        ALPHABET[usize::try_from(bits >> (18 - 6 * slot) & 63).unwrap_or_default()],
                    )
                } else {
                    '='
                }
            })
        })
        .collect()
}

fn mish(chunks: &[Chunk], base: u64) -> Vec<u8> {
    let total: u64 = chunks.iter().map(|chunk| chunk.sectors).sum();
    let mut table = b"mish".to_vec();
    table.extend_from_slice(&1u32.to_be_bytes());
    table.extend_from_slice(&0u64.to_be_bytes());
    table.extend_from_slice(&total.to_be_bytes());
    table.extend_from_slice(&base.to_be_bytes());
    table.resize(0xC8, 0);
    table.extend_from_slice(
        &u32::try_from(chunks.len() + 1)
            .unwrap_or_default()
            .to_be_bytes(),
    );
    let mut sector = 0;
    let mut offset = 0;
    for chunk in chunks {
        let length = u64::try_from(chunk.packed.len()).unwrap_or_default();
        table.extend_from_slice(&chunk.kind.to_be_bytes());
        table.extend_from_slice(&0u32.to_be_bytes());
        for field in [sector, chunk.sectors, offset, length] {
            table.extend_from_slice(&field.to_be_bytes());
        }
        sector += chunk.sectors;
        offset += length;
    }
    table.extend_from_slice(&u32::MAX.to_be_bytes());
    table.resize(table.len() + 36, 0);
    table
}

fn image(partitions: &[(&str, Vec<Chunk>)]) -> Vec<u8> {
    let mut fork = Vec::new();
    let mut dicts = String::new();
    for (name, chunks) in partitions {
        let base = u64::try_from(fork.len()).unwrap_or_default();
        for chunk in chunks {
            fork.extend_from_slice(&chunk.packed);
        }
        let dict = format!(
            "<dict><key>Attributes</key><string>0x0050</string><key>CFName</key><string>{name}</string><key>Data</key><data>\n{}\n</data><key>Name</key><string>{name}</string></dict>",
            base64(&mish(chunks, base))
        );
        dicts.push_str(&dict);
    }
    let xml = format!(
        "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>resource-fork</key><dict><key>blkx</key><array>{dicts}</array><key>plst</key><array></array></dict></dict></plist>"
    );
    let mut koly = vec![0; SECTOR];
    koly.splice(..12, *b"koly\0\0\0\x04\0\0\x02\0");
    let fork_length = u64::try_from(fork.len()).unwrap_or_default();
    let xml_length = u64::try_from(xml.len()).unwrap_or_default();
    koly.splice(0x20..0x28, fork_length.to_be_bytes());
    koly.splice(0xD8..0xE0, fork_length.to_be_bytes());
    koly.splice(0xE0..0xE8, xml_length.to_be_bytes());
    fork.extend_from_slice(xml.as_bytes());
    fork.extend(koly);
    fork
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap_or_default();
    encoder.finish().unwrap_or_default()
}

fn bzip2(data: &[u8]) -> Vec<u8> {
    let mut encoder = BzEncoder::new(Vec::new(), bzip2::Compression::default());
    encoder.write_all(data).unwrap_or_default();
    encoder.finish().unwrap_or_default()
}

fn pattern() -> Vec<u8> {
    (0..2 * SECTOR)
        .map(|index| u8::try_from(index % 251).unwrap_or_default())
        .collect()
}

fn sample() -> Vec<u8> {
    let raw = vec![b'r'; SECTOR];
    let pattern = pattern();
    image(&[
        (
            "Driver Descriptor Map (DDM : 0)",
            vec![Chunk {
                kind: 1,
                sectors: 1,
                packed: raw,
            }],
        ),
        (
            "disk image (Apple_HFS : 1)",
            vec![
                Chunk {
                    kind: 0x8000_0005,
                    sectors: 2,
                    packed: zlib(&pattern),
                },
                Chunk {
                    kind: 2,
                    sectors: 3,
                    packed: Vec::new(),
                },
                Chunk {
                    kind: 0x8000_0006,
                    sectors: 2,
                    packed: bzip2(&pattern),
                },
                Chunk {
                    kind: 0x7FFF_FFFE,
                    sectors: 0,
                    packed: Vec::new(),
                },
                Chunk {
                    kind: 0x8000_0004,
                    sectors: 1,
                    packed: ADC.to_vec(),
                },
            ],
        ),
    ])
}

#[test]
fn every_partition_becomes_an_entry() {
    let entries = open(&sample(), Format::Dmg);
    assert_eq!(
        sizes(&entries),
        [
            ("0.Driver Descriptor Map (DDM : 0).img".to_owned(), SECTOR),
            ("1.disk image (Apple_HFS : 1).img".to_owned(), 8 * SECTOR),
        ]
    );
}

#[test]
fn chunks_decode_in_place() {
    let entries = open(&sample(), Format::Dmg);
    let partition = entries
        .iter()
        .nth(1)
        .map(|(_, data)| data.to_vec())
        .unwrap_or_default();
    let pattern = pattern();
    assert_eq!(partition.get(..2 * SECTOR), Some(pattern.as_slice()));
    assert!(
        partition
            .get(2 * SECTOR..5 * SECTOR)
            .is_some_and(|zeros| zeros.iter().all(|&byte| byte == 0))
    );
    assert_eq!(
        partition.get(5 * SECTOR..7 * SECTOR),
        Some(pattern.as_slice())
    );
    assert_eq!(
        partition.get(7 * SECTOR..7 * SECTOR + 13),
        Some(&b"abcabcabcabca"[..])
    );
}

#[test]
fn lzfse_chunks_are_reported() {
    let image = image(&[(
        "x",
        vec![Chunk {
            kind: 0x8000_0007,
            sectors: 1,
            packed: vec![0; 8],
        }],
    )]);
    assert!(unpack(&image, Format::Dmg).is_err());
}

#[test]
fn damaged_images_do_not_panic() {
    survives_damage(&sample(), Format::Dmg);
}
