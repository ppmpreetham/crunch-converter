use std::error::Error;
use std::io::Write;

use crunch_testing::Format;
use flate2::Compression;
use flate2::write::ZlibEncoder;

pub fn markdown(input: &[u8], from: Format) -> String {
    crunch_document::convert(input, from, Format::Markdown).map_or_else(
        |error| {
            let cause = error.source().map(ToString::to_string).unwrap_or_default();
            format!("error: {error}: {cause}")
        },
        |markdown| String::from_utf8_lossy(&markdown).into_owned(),
    )
}

pub fn zlib(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).expect("compress");
    encoder.finish().expect("compress")
}

pub fn be16(value: usize) -> [u8; 2] {
    u16::try_from(value).expect("u16").to_be_bytes()
}

pub fn be32(value: usize) -> [u8; 4] {
    u32::try_from(value).expect("u32").to_be_bytes()
}

pub fn le16(value: usize) -> [u8; 2] {
    u16::try_from(value).expect("u16").to_le_bytes()
}

pub fn le32(value: usize) -> [u8; 4] {
    u32::try_from(value).expect("u32").to_le_bytes()
}

pub fn le64(value: usize) -> [u8; 8] {
    u64::try_from(value).expect("u64").to_le_bytes()
}

pub fn le32s(values: &[usize]) -> Vec<u8> {
    values.iter().flat_map(|&value| le32(value)).collect()
}

pub fn be32s(values: &[usize]) -> Vec<u8> {
    values.iter().flat_map(|&value| be32(value)).collect()
}

pub fn le64s(values: &[usize]) -> Vec<u8> {
    values.iter().flat_map(|&value| le64(value)).collect()
}

pub fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

pub fn palm_database(kind: [u8; 8], records: &[Vec<u8>]) -> Vec<u8> {
    let mut file = vec![0; 60];
    file[..4].copy_from_slice(b"test");
    file.extend_from_slice(&kind);
    file.extend_from_slice(&[0; 8]);
    file.extend_from_slice(&be16(records.len()));
    let mut offset = 78 + records.len() * 8 + 2;
    for record in records {
        file.extend_from_slice(&be32(offset));
        file.extend_from_slice(&[0; 4]);
        offset += record.len();
    }
    file.extend_from_slice(&[0; 2]);
    for record in records {
        file.extend_from_slice(record);
    }
    file
}

pub fn put(buffer: &mut Vec<u8>, offset: usize, bytes: &[u8]) {
    if buffer.len() < offset + bytes.len() {
        buffer.resize(offset + bytes.len(), 0);
    }
    buffer[offset..offset + bytes.len()].copy_from_slice(bytes);
}

#[derive(Default)]
pub struct Bits {
    bytes: Vec<u8>,
    buffer: u16,
    count: u32,
}

impl Bits {
    pub fn write(&mut self, value: usize, count: u32) {
        (0..count).rev().for_each(|bit| {
            self.buffer = (self.buffer << 1) | u16::from((value >> bit) & 1 == 1);
            self.count += 1;
            if self.count == 16 {
                self.bytes.extend_from_slice(&self.buffer.to_le_bytes());
                (self.buffer, self.count) = (0, 0);
            }
        });
    }

    pub fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.write(0, 16 - self.count);
        }
        self.bytes
    }
}

pub fn lzx_verbatim(data: &[u8], offsets: usize) -> Vec<u8> {
    let mut bits = Bits::default();
    bits.write(0, 1);
    bits.write(1, 3);
    bits.write(data.len() >> 8, 16);
    bits.write(data.len() & 0xff, 8);
    let pretree = |bits: &mut Bits| {
        (0..20).for_each(|symbol| bits.write(usize::from(symbol == 0 || symbol == 9), 4));
    };
    pretree(&mut bits);
    (0..256).for_each(|_| bits.write(1, 1));
    pretree(&mut bits);
    (0..offsets).for_each(|_| bits.write(0, 1));
    pretree(&mut bits);
    (0..249).for_each(|_| bits.write(0, 1));
    for &byte in data {
        bits.write(usize::from(byte), 8);
    }
    bits.finish()
}
