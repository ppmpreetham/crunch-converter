use std::io::Write;

use cpio::newc;
use crunch_archive::unpack;
use crunch_testing::Format;
use lzma_rust2::{XzOptions, XzWriter};
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use super::{contents, open, pairs, survives_damage};

const GZIP: &[u8] = include_bytes!("../fixtures/gzip.rpm");
const BZIP2: &[u8] = include_bytes!("../fixtures/bzip2.rpm");
const STRING: u32 = 6;

fn header(tags: &[(u32, &[u8])]) -> Vec<u8> {
    let mut index = Vec::new();
    let mut store = Vec::new();
    for &(tag, value) in tags {
        let offset = u32::try_from(store.len()).unwrap_or_default();
        for field in [tag, STRING, offset, 1] {
            index.extend_from_slice(&field.to_be_bytes());
        }
        store.extend_from_slice(value);
    }
    let mut header = vec![0x8E, 0xAD, 0xE8, 0x01, 0, 0, 0, 0];
    for size in [tags.len(), store.len()] {
        header.extend_from_slice(&u32::try_from(size).unwrap_or_default().to_be_bytes());
    }
    header.extend(index);
    header.extend(store);
    header
}

fn cpio_payload() -> Vec<u8> {
    let directory = newc::Builder::new("./usr/doc")
        .mode(0o040_755)
        .write(Vec::new(), 0)
        .finish()
        .unwrap_or_default();
    let mut file = newc::Builder::new("./usr/doc/readme.txt")
        .mode(0o100_644)
        .write(directory, 6);
    file.write_all(b"hello\n").unwrap_or_default();
    newc::trailer(file.finish().unwrap_or_default()).unwrap_or_default()
}

fn package(compressor: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut lead = vec![0; 96];
    lead.splice(..4, [0xED, 0xAB, 0xEE, 0xDB]);
    lead.splice(78..80, [0, 5]);
    lead.extend(header(&[(1000, b"odd\0")]));
    lead.resize(lead.len().next_multiple_of(8), 0);
    lead.extend(header(&[(1124, b"cpio\0"), (1125, compressor)]));
    lead.extend_from_slice(payload);
    lead
}

fn xz(data: &[u8]) -> Vec<u8> {
    XzWriter::new(Vec::new(), XzOptions::with_preset(1))
        .and_then(|mut writer| {
            writer.write_all(data)?;
            writer.finish()
        })
        .unwrap_or_default()
}

#[test]
fn gzip_and_bzip2_payloads_unpack_to_regular_files() {
    for package in [GZIP, BZIP2] {
        let entries = open(package, Format::Rpm);
        let names: Vec<String> = contents(&entries)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["etc/file1", "etc/file2", "etc/file3"]);
    }
}

#[test]
fn xz_and_zstd_payloads_follow_the_compressor_tag() {
    let cpio = cpio_payload();
    let expected = pairs(&[("usr/doc/readme.txt", "hello\n")]);
    for package in [
        package(b"xz\0", &xz(&cpio)),
        package(
            b"zstd\0",
            &compress_to_vec(cpio.as_slice(), CompressionLevel::Fastest),
        ),
    ] {
        let entries = open(&package, Format::Rpm);
        assert_eq!(contents(&entries), expected);
    }
}

#[test]
fn unknown_compressors_are_rejected() {
    let package = package(b"brotli\0", &cpio_payload());
    assert!(unpack(&package, Format::Rpm).is_err());
}

#[test]
fn damaged_packages_do_not_panic() {
    survives_damage(GZIP, Format::Rpm);
}
