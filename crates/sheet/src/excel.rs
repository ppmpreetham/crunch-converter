use std::io::Cursor;

use calamine::{Data, Reader, open_workbook_auto_from_rs};
use crunch_core::BoxError;
use rust_xlsxwriter::{Workbook, Worksheet, XlsxError};

use super::table::Table;

pub fn read(input: &[u8]) -> Result<Vec<Table>, BoxError> {
    Ok(open_workbook_auto_from_rs(Cursor::new(input))?
        .worksheets()
        .into_iter()
        .map(|(name, range)| Table {
            name,
            width: range.width(),
            cells: range.rows().flatten().cloned().collect(),
        })
        .collect())
}

pub fn write(tables: &[Table]) -> Result<Vec<u8>, BoxError> {
    let mut workbook = Workbook::new();
    tables
        .iter()
        .try_for_each(|table| -> Result<(), BoxError> {
            let sheet = workbook.add_worksheet().set_name(&table.name)?;
            table.rows().enumerate().try_for_each(|(row, cells)| {
                cells.iter().enumerate().try_for_each(|(column, cell)| {
                    write_cell(sheet, row.try_into()?, column.try_into()?, cell)
                })
            })
        })?;
    Ok(workbook.save_to_buffer()?)
}

fn write_cell(sheet: &mut Worksheet, row: u32, column: u16, cell: &Data) -> Result<(), BoxError> {
    let written: Result<&mut Worksheet, XlsxError> = match cell {
        Data::Empty => return Ok(()),
        Data::Float(value) => sheet.write_number(row, column, *value),
        Data::Int(value) => match i32::try_from(*value) {
            Ok(value) => sheet.write_number(row, column, f64::from(value)),
            Err(_) => sheet.write_string(row, column, value.to_string()),
        },
        Data::Bool(value) => sheet.write_boolean(row, column, *value),
        other => sheet.write_string(row, column, other.to_string()),
    };
    written?;
    Ok(())
}
