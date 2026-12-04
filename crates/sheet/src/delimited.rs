use crunch_core::BoxError;
use csv::{ReaderBuilder, WriterBuilder};

use super::table::{Table, parse_cell};

pub fn read(input: &[u8], delimiter: u8) -> Result<Vec<Table>, BoxError> {
    let rows = ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(input)
        .records()
        .map(|record| Ok(record?.iter().map(parse_cell).collect()))
        .collect::<Result<_, BoxError>>()?;
    Ok(vec![Table::from_rows("Sheet1".to_owned(), rows)])
}

pub fn write(table: &Table, delimiter: u8) -> Result<Vec<u8>, BoxError> {
    let mut writer = WriterBuilder::new()
        .delimiter(delimiter)
        .from_writer(Vec::new());
    table
        .rows()
        .try_for_each(|row| writer.write_record(row.iter().map(ToString::to_string)))?;
    Ok(writer
        .into_inner()
        .map_err(csv::IntoInnerError::into_error)?)
}
