use calamine::Data;
use crunch_core::BoxError;
use crunch_document::{StarCell, read_star_calc};

use super::config::MAX_CELLS;
use super::table::Table;

pub fn read(input: &[u8]) -> Result<Vec<Table>, BoxError> {
    read_star_calc(input)?
        .into_iter()
        .map(|(name, cells)| {
            let height = cells.iter().map(|(row, _, _)| row + 1).max().unwrap_or(0);
            let width = cells
                .iter()
                .map(|(_, column, _)| column + 1)
                .max()
                .unwrap_or(0);
            if height.saturating_mul(width) > MAX_CELLS {
                return Err("the sheet is too large".into());
            }
            let mut rows = vec![vec![Data::Empty; width]; height];
            for (row, column, cell) in cells {
                if let Some(slot) = rows.get_mut(row).and_then(|cells| cells.get_mut(column)) {
                    *slot = match cell {
                        StarCell::Number(value) => Data::Float(value),
                        StarCell::Text(text) => Data::String(text),
                    };
                }
            }
            Ok(Table::from_rows(name, rows))
        })
        .collect()
}
