use calamine::{Data, ExcelDateTime, ExcelDateTimeType};

const MODERN: u8 = 5;
const EMPTY: u8 = 0;
const NUMBER: u8 = 2;
const TEXT: u8 = 3;
const DATE: u8 = 5;
const BOOLEAN: u8 = 6;
const DURATION: u8 = 7;
const ERROR: u8 = 8;
const RICH_TEXT: u8 = 9;
const CURRENCY: u8 = 10;
const DECIMAL_BIAS: i32 = 0x1820;
const SECONDS_PER_DAY: f64 = 86_400.0;
const EPOCH_SERIAL: f64 = 36_892.0;
const ERROR_TEXT: &str = "#ERROR";

pub struct Lookup {
    pub strings: Vec<(u64, String)>,
    pub rich_text: Vec<(u64, String)>,
}

#[derive(Default)]
struct Values {
    decimal: Option<f64>,
    double: Option<f64>,
    seconds: Option<f64>,
    string: Option<u32>,
    rich: Option<u32>,
}

pub fn cell(bytes: &[u8], lookup: &Lookup) -> Data {
    let Some(&version) = bytes.first() else {
        return Data::Empty;
    };
    let (kind, values) = if version == MODERN {
        (bytes.get(1).copied(), modern(bytes))
    } else {
        let kind = if version >= 4 {
            bytes.get(1)
        } else {
            bytes.get(2)
        };
        (kind.copied(), legacy(bytes, version))
    };
    let Some(values) = values else {
        return Data::Empty;
    };
    match kind.unwrap_or(EMPTY) {
        NUMBER | CURRENCY => values
            .decimal
            .or(values.double)
            .map_or(Data::Empty, Data::Float),
        TEXT => text(&lookup.strings, values.string),
        RICH_TEXT => text(&lookup.rich_text, values.rich),
        DATE => values.seconds.map_or(Data::Empty, |seconds| {
            moment(
                seconds / SECONDS_PER_DAY + EPOCH_SERIAL,
                ExcelDateTimeType::DateTime,
            )
        }),
        BOOLEAN => Data::Bool(values.double.is_some_and(|value| value > 0.0)),
        DURATION => values.double.map_or(Data::Empty, |seconds| {
            moment(seconds / SECONDS_PER_DAY, ExcelDateTimeType::TimeDelta)
        }),
        ERROR => Data::String(ERROR_TEXT.to_owned()),
        _ => Data::Empty,
    }
}

fn moment(value: f64, kind: ExcelDateTimeType) -> Data {
    Data::DateTime(ExcelDateTime::new(value, kind, false))
}

fn text(table: &[(u64, String)], key: Option<u32>) -> Data {
    key.and_then(|key| table.iter().find(|(entry, _)| *entry == u64::from(key)))
        .map_or(Data::Empty, |(_, text)| Data::String(text.clone()))
}

fn modern(bytes: &[u8]) -> Option<Values> {
    let fields = u32_at(bytes, 8)?;
    let mut offset = 12;
    let mut values = Values::default();
    if fields & 0x1 != 0 {
        values.decimal = Some(decimal(bytes.get(offset..offset + 16)?)?);
        offset += 16;
    }
    if fields & 0x2 != 0 {
        values.double = Some(f64_at(bytes, offset)?);
        offset += 8;
    }
    if fields & 0x4 != 0 {
        values.seconds = Some(f64_at(bytes, offset)?);
        offset += 8;
    }
    if fields & 0x8 != 0 {
        values.string = Some(u32_at(bytes, offset)?);
        offset += 4;
    }
    if fields & 0x10 != 0 {
        values.rich = Some(u32_at(bytes, offset)?);
    }
    Some(values)
}

fn legacy(bytes: &[u8], version: u8) -> Option<Values> {
    let flags = u32_at(bytes, 4)?;
    let wide = version > 1;
    let mut offset = if wide { 12 } else { 8 };
    let mut values = Values::default();
    offset += count(flags & 0x2) * 4;
    offset += count(flags & if wide { 0x0d8c } else { 0x018c }) * 4;
    if flags & 0x200 != 0 {
        values.rich = Some(u32_at(bytes, offset)?);
        offset += 4;
    }
    offset += count(flags & if wide { 0x3000 } else { 0x1000 }) * 4;
    if flags & 0x10 != 0 {
        values.string = Some(u32_at(bytes, offset)?);
        offset += 4;
    }
    if flags & 0x20 != 0 {
        values.double = Some(f64_at(bytes, offset)?);
        offset += 8;
    }
    if flags & 0x40 != 0 {
        values.seconds = Some(f64_at(bytes, offset)?);
    }
    Some(values)
}

fn count(bits: u32) -> usize {
    usize::try_from(bits.count_ones()).unwrap_or_default()
}

fn decimal(bytes: &[u8]) -> Option<f64> {
    let (&high, rest) = bytes.split_last()?;
    let (&low, digits) = rest.split_last()?;
    let exponent = ((i32::from(high & 0x7f) << 7) | i32::from(low >> 1)) - DECIMAL_BIAS;
    let mantissa = digits
        .iter()
        .rev()
        .fold(f64::from(low & 1), |value, &byte| {
            value * 256.0 + f64::from(byte)
        });
    let magnitude = if exponent < 0 {
        mantissa / 10_f64.powi(-exponent)
    } else {
        mantissa * 10_f64.powi(exponent)
    };
    Some(if high & 0x80 == 0 {
        magnitude
    } else {
        -magnitude
    })
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn f64_at(bytes: &[u8], offset: usize) -> Option<f64> {
    Some(f64::from_le_bytes(
        bytes.get(offset..offset + 8)?.try_into().ok()?,
    ))
}
