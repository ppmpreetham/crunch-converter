use crunch_core::BoxError;

use super::edit::paragraphs;
use super::encoding::Encoding;
use super::zone::Zone;
use super::{decrypt, stream};

const STREAM: &str = "StarCalcDocument";
const SIGNATURE_BYTE: usize = 1;
const SIGNATURE: u8 = 0x42;
const DOCUMENTS: [u16; 2] = [0x4220, 0x422d];
const MULTI_RECORDS: [u16; 10] = [
    0x4224, 0x4225, 0x4226, 0x4227, 0x422e, 0x422f, 0x4230, 0x4231, 0x4234, 0x4239,
];
const TABLE: u16 = 0x4222;
const FLAGS: u16 = 0x4221;
const CHARSET: u16 = 0x422c;
const COLUMNS: u16 = 0x4240;
const TABLE_OPTIONS: u16 = 0x4242;
const CELLS: u16 = 0x4250;
const COLUMN_INDEX_VERSION: u16 = 6;
const CELL_FLAGS_VERSION: u16 = 7;
const CACHED_RESULT_VERSION: u16 = 8;
const VALUE: u8 = 1;
const STRING: u8 = 2;
const FORMULA: u8 = 3;
const NOTE: u8 = 4;
const EDIT: u8 = 5;
const SYMBOL: u8 = 6;
const CACHED_NUMBER: u8 = 0x08;
const CACHED_STRING: u8 = 0x10;
const DEFAULT_NAME: &str = "Sheet";

pub enum Cell {
    Number(f64),
    Text(String),
}

type Cells = Vec<(usize, usize, Cell)>;

pub fn read(input: &[u8]) -> Result<Vec<(String, Cells)>, BoxError> {
    let data = decrypt(stream(input, &[STREAM])?, SIGNATURE_BYTE, SIGNATURE);
    let mut zone = Zone::new(&data);
    if !DOCUMENTS.contains(&zone.u16()?) {
        return Err("the StarCalc document header is missing".into());
    }
    let end = zone.calc_record()?;
    let mut version = 0;
    let mut encoding = Encoding::default();
    let mut tables = Vec::new();
    while zone.before(end, 2) {
        let id = zone.u16()?;
        if id == TABLE {
            tables.push(table(&mut zone, version, encoding)?);
        } else if MULTI_RECORDS.contains(&id) {
            let multi = zone.multi_record()?;
            zone.seek(multi.after)?;
        } else {
            let record_end = zone.calc_record()?;
            if id == FLAGS {
                version = document_version(&mut zone, record_end)?;
            } else if id == CHARSET {
                zone.u8()?;
                let charset = zone.u8()?;
                encoding = Encoding::from_id(u16::from(charset));
            }
            zone.seek(record_end)?;
        }
    }
    Ok(tables)
}

fn document_version(zone: &mut Zone<'_>, end: usize) -> Result<u16, BoxError> {
    let mut version = zone.u16()?;
    zone.raw_string()?;
    zone.u8()?;
    zone.raw_string()?;
    for width in [2, 1, 2] {
        if zone.before(end, width) {
            zone.skip(width)?;
        }
    }
    if zone.before(end, 2) {
        version = zone.u16()?;
    }
    Ok(version)
}

fn table(
    zone: &mut Zone<'_>,
    version: u16,
    encoding: Encoding,
) -> Result<(String, Cells), BoxError> {
    let end = zone.calc_record()?;
    let mut name = DEFAULT_NAME.to_owned();
    let mut cells = Vec::new();
    while zone.before(end, 2) {
        let id = zone.u16()?;
        if id == COLUMNS {
            columns(zone, version, encoding, &mut cells)?;
        } else {
            let record_end = zone.calc_record()?;
            if id == TABLE_OPTIONS {
                name = zone.string(encoding)?;
            }
            zone.seek(record_end)?;
        }
    }
    zone.seek(end)?;
    Ok((name, cells))
}

fn columns(
    zone: &mut Zone<'_>,
    version: u16,
    encoding: Encoding,
    cells: &mut Cells,
) -> Result<(), BoxError> {
    let multi = zone.multi_record()?;
    let mut column = 0;
    let mut entries = multi.sizes.iter();
    while zone.before(multi.data_end, 1) {
        if version >= COLUMN_INDEX_VERSION {
            column = usize::from(zone.u8()?);
        }
        let Some(&size) = entries.next() else {
            break;
        };
        let entry_end = zone.position() + size;
        while zone.before(entry_end, 2) {
            if zone.u16()? == CELLS {
                cell_data(zone, version, encoding, column, cells)?;
            } else {
                let record_end = zone.calc_record()?;
                zone.seek(record_end)?;
            }
        }
        zone.seek(entry_end)?;
        column += 1;
    }
    zone.seek(multi.after)
}

fn cell_data(
    zone: &mut Zone<'_>,
    version: u16,
    encoding: Encoding,
    column: usize,
    cells: &mut Cells,
) -> Result<(), BoxError> {
    let multi = zone.multi_record()?;
    let mut formulas = multi.sizes.iter();
    (0..zone.u16()?).try_for_each(|_| {
        let row = usize::from(zone.u16()?);
        let kind = zone.u8()?;
        if version >= CELL_FLAGS_VERSION && matches!(kind, VALUE | STRING | NOTE | EDIT | SYMBOL) {
            let flags = zone.u8()?;
            zone.skip(usize::from(flags & 0x0f))?;
        }
        let value = match kind {
            VALUE => Some(Cell::Number(zone.f64()?)),
            STRING | SYMBOL => Some(Cell::Text(zone.string(encoding)?)),
            FORMULA => {
                let size = *formulas.next().ok_or("a formula cell has no size")?;
                formula(zone, version, size, encoding)?
            }
            NOTE => None,
            EDIT => Some(Cell::Text(paragraphs(zone, encoding)?.join("\n"))),
            _ => return Err::<(), BoxError>("a StarCalc cell has an unknown type".into()),
        };
        if let Some(value) = value {
            cells.push((row, column, value));
        }
        Ok(())
    })?;
    zone.seek(multi.after)
}

fn formula(
    zone: &mut Zone<'_>,
    version: u16,
    size: usize,
    encoding: Encoding,
) -> Result<Option<Cell>, BoxError> {
    let end = zone.position() + size;
    let mut result = None;
    if version >= CACHED_RESULT_VERSION {
        let mut skip = zone.u8()?;
        if skip & 0x10 != 0 && skip & 0x0f >= 4 {
            zone.u32()?;
            skip -= 4;
        }
        zone.skip(usize::from(skip & 0x0f))?;
        let flags = zone.u8()?;
        zone.u16()?;
        if flags & CACHED_NUMBER != 0 {
            result = Some(Cell::Number(zone.f64()?));
        }
        if flags & CACHED_STRING != 0 {
            let text = zone.string(encoding)?;
            if !text.is_empty() {
                result = Some(Cell::Text(text));
            }
        }
    }
    zone.seek(end)?;
    Ok(result)
}
