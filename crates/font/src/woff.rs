use crunch_core::BoxError;
use miniz_oxide::deflate::compress_to_vec_zlib;
use ttf_parser::RawFace;

use super::config::{
    SFNT_ENTRY_SIZE, SFNT_HEADER_SIZE, WOFF_ENTRY_SIZE, WOFF_HEADER_SIZE, WOFF_SIGNATURE,
    ZLIB_LEVEL,
};

struct Table<'a> {
    tag: [u8; 4],
    check_sum: u32,
    original: &'a [u8],
    stored: Vec<u8>,
}

pub fn encode(sfnt: &[u8]) -> Result<Vec<u8>, BoxError> {
    let tables = RawFace::parse(sfnt, 0)?
        .table_records
        .into_iter()
        .map(|record| -> Result<Table<'_>, BoxError> {
            let start = usize::try_from(record.offset)?;
            let original = sfnt
                .get(start..start + usize::try_from(record.length)?)
                .ok_or("a table points outside the font")?;
            let packed = compress_to_vec_zlib(original, ZLIB_LEVEL);
            Ok(Table {
                tag: record.tag.to_bytes(),
                check_sum: record.check_sum,
                original,
                stored: if packed.len() < original.len() {
                    packed
                } else {
                    original.to_vec()
                },
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let data_start = WOFF_HEADER_SIZE + WOFF_ENTRY_SIZE * tables.len();
    let (directory, data) = tables.iter().try_fold(
        (Vec::new(), Vec::new()),
        |(mut directory, mut data): (Vec<u8>, Vec<u8>), table| -> Result<_, BoxError> {
            directory.extend_from_slice(&table.tag);
            [
                data_start + data.len(),
                table.stored.len(),
                table.original.len(),
            ]
            .into_iter()
            .try_for_each(|value| -> Result<(), BoxError> {
                directory.extend_from_slice(&u32::try_from(value)?.to_be_bytes());
                Ok(())
            })?;
            directory.extend_from_slice(&table.check_sum.to_be_bytes());
            data.extend_from_slice(&table.stored);
            data.resize(data.len().next_multiple_of(4), 0);
            Ok((directory, data))
        },
    )?;
    let sfnt_size = SFNT_HEADER_SIZE
        + tables
            .iter()
            .map(|table| SFNT_ENTRY_SIZE + table.original.len().next_multiple_of(4))
            .sum::<usize>();
    let mut woff = Vec::with_capacity(data_start + data.len());
    woff.extend_from_slice(WOFF_SIGNATURE);
    woff.extend_from_slice(sfnt.get(..4).ok_or("the font is empty")?);
    woff.extend_from_slice(&u32::try_from(data_start + data.len())?.to_be_bytes());
    woff.extend_from_slice(&u16::try_from(tables.len())?.to_be_bytes());
    woff.extend_from_slice(&[0, 0]);
    woff.extend_from_slice(&u32::try_from(sfnt_size)?.to_be_bytes());
    woff.extend_from_slice(&[0, 1, 0, 0]);
    woff.resize(WOFF_HEADER_SIZE, 0);
    woff.extend_from_slice(&directory);
    woff.extend_from_slice(&data);
    Ok(woff)
}
