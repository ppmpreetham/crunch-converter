mod storage;

use calamine::Data;
use crunch_core::BoxError;
use crunch_iwork::{Archive, Message, plain};

use super::config::{MAX_CELLS, TILE_ROWS};
use super::table::Table;
use storage::{Lookup, cell};

const DOCUMENT: u32 = 1;
const SHEET: u32 = 2;
const TABLE_INFO: u32 = 6000;
const DOCUMENT_SHEETS: u32 = 1;
const SHEET_NAME: u32 = 1;
const SHEET_DRAWABLES: u32 = 2;
const INFO_MODEL: u32 = 2;
const MODEL_STORE: u32 = 4;
const MODEL_ROWS: u32 = 6;
const MODEL_COLUMNS: u32 = 7;
const MODEL_NAME: u32 = 8;
const STORE_TILES: u32 = 3;
const STORE_STRINGS: u32 = 4;
const STORE_RICH_TEXT: u32 = 17;
const TILES_ENTRIES: u32 = 1;
const TILES_SIZE: u32 = 2;
const TILE_IDENTIFIER: u32 = 1;
const TILE_REFERENCE: u32 = 2;
const TILE_BNC: u32 = 7;
const TILE_ROWS_FIELD: u32 = 5;
const ROW_INDEX: u32 = 1;
const ROW_OLD_BUFFER: u32 = 3;
const ROW_OLD_OFFSETS: u32 = 4;
const ROW_BUFFER: u32 = 6;
const ROW_OFFSETS: u32 = 7;
const ROW_WIDE: u32 = 8;
const LIST_ENTRIES: u32 = 3;
const ENTRY_KEY: u32 = 1;
const ENTRY_STRING: u32 = 3;
const ENTRY_RICH_TEXT: u32 = 9;
const PAYLOAD_STORAGE: u32 = 1;
const ABSENT: u16 = u16::MAX;
const WIDE_UNIT: usize = 4;

pub fn read(input: &[u8]) -> Result<Vec<Table>, BoxError> {
    let archive = Archive::open(input)?;
    let tables: Vec<Table> = archive
        .of_kind(DOCUMENT)
        .filter_map(|document| archive.message(document))
        .flat_map(|document| document.references(DOCUMENT_SHEETS).collect::<Vec<_>>())
        .filter(|&sheet| archive.kind(sheet) == Some(SHEET))
        .map(|sheet| sheet_tables(&archive, sheet))
        .collect::<Result<Vec<_>, BoxError>>()?
        .into_iter()
        .flatten()
        .collect();
    if tables.is_empty() {
        return Err("the document has no tables".into());
    }
    Ok(tables)
}

fn sheet_tables(archive: &Archive, sheet: u64) -> Result<Vec<Table>, BoxError> {
    let message = archive.message(sheet).unwrap_or_default();
    let name = message.string(SHEET_NAME).unwrap_or("Sheet");
    let models: Vec<Message<'_>> = message
        .references(SHEET_DRAWABLES)
        .filter(|&drawable| archive.kind(drawable) == Some(TABLE_INFO))
        .filter_map(|info| archive.message(archive.message(info)?.reference(INFO_MODEL)?))
        .collect();
    let single = models.len() == 1;
    models
        .into_iter()
        .map(|model| {
            let table = model.string(MODEL_NAME).unwrap_or_default();
            let title = if single || table.is_empty() {
                name.to_owned()
            } else {
                format!("{name} - {table}")
            };
            Ok(Table::from_rows(title, rows(archive, model)?))
        })
        .collect()
}

fn rows(archive: &Archive, model: Message<'_>) -> Result<Vec<Vec<Data>>, BoxError> {
    let height = usize::try_from(model.varint(MODEL_ROWS).unwrap_or_default())?;
    let width = usize::try_from(model.varint(MODEL_COLUMNS).unwrap_or_default())?;
    if height.saturating_mul(width) > MAX_CELLS {
        return Err("the table is too large".into());
    }
    let store = model.message(MODEL_STORE).unwrap_or_default();
    let lookup = Lookup {
        strings: entries(archive, store.reference(STORE_STRINGS), |entry| {
            entry.string(ENTRY_STRING).map(str::to_owned)
        }),
        rich_text: entries(archive, store.reference(STORE_RICH_TEXT), |entry| {
            let payload = archive.message(entry.reference(ENTRY_RICH_TEXT)?)?;
            Some(plain(archive, payload.reference(PAYLOAD_STORAGE)?))
        }),
    };
    let mut grid = vec![vec![Data::Empty; width]; height];
    let tiles = store.message(STORE_TILES).unwrap_or_default();
    let tile_rows = usize::try_from(tiles.varint(TILES_SIZE).unwrap_or(TILE_ROWS))?;
    tiles.messages(TILES_ENTRIES).try_for_each(|tile| {
        let first = usize::try_from(tile.varint(TILE_IDENTIFIER).unwrap_or_default())?
            .saturating_mul(tile_rows);
        let Some(content) = tile
            .reference(TILE_REFERENCE)
            .and_then(|id| archive.message(id))
        else {
            return Ok(());
        };
        let modern = content.varint(TILE_BNC) != Some(0);
        content.messages(TILE_ROWS_FIELD).try_for_each(|row| {
            let index =
                first.saturating_add(usize::try_from(row.varint(ROW_INDEX).unwrap_or_default())?);
            if let Some(cells) = grid.get_mut(index) {
                fill(cells, row, modern, &lookup);
            }
            Ok::<(), BoxError>(())
        })
    })?;
    Ok(trim(grid))
}

fn trim(mut grid: Vec<Vec<Data>>) -> Vec<Vec<Data>> {
    let filled = |cell: &Data| *cell != Data::Empty;
    let height = grid
        .iter()
        .rposition(|row| row.iter().any(filled))
        .map_or(0, |last| last + 1);
    let width = grid
        .iter()
        .filter_map(|row| row.iter().rposition(filled))
        .max()
        .map_or(0, |last| last + 1);
    grid.truncate(height);
    for row in &mut grid {
        row.truncate(width);
    }
    grid
}

fn entries<T>(
    archive: &Archive,
    list: Option<u64>,
    value: impl Fn(Message<'_>) -> Option<T>,
) -> Vec<(u64, T)> {
    list.and_then(|list| archive.message(list))
        .into_iter()
        .flat_map(|list| list.messages(LIST_ENTRIES))
        .filter_map(|entry| Some((entry.varint(ENTRY_KEY)?, value(entry)?)))
        .collect()
}

fn fill(cells: &mut [Data], row: Message<'_>, modern: bool, lookup: &Lookup) {
    let (buffer, offsets, wide) = match (row.bytes(ROW_BUFFER), row.bytes(ROW_OFFSETS)) {
        (Some(buffer), Some(offsets)) if modern => (
            buffer,
            offsets,
            row.varint(ROW_WIDE).is_some_and(|wide| wide != 0),
        ),
        _ => (
            row.bytes(ROW_OLD_BUFFER).unwrap_or_default(),
            row.bytes(ROW_OLD_OFFSETS).unwrap_or_default(),
            false,
        ),
    };
    let unit = if wide { WIDE_UNIT } else { 1 };
    let starts: Vec<(usize, usize)> = offsets
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .enumerate()
        .filter(|&(_, offset)| offset != ABSENT)
        .map(|(column, offset)| (column, usize::from(offset) * unit))
        .collect();
    starts
        .iter()
        .enumerate()
        .for_each(|(index, &(column, start))| {
            let end = starts.get(index + 1).map_or(buffer.len(), |&(_, end)| end);
            if let (Some(slot), Some(bytes)) = (cells.get_mut(column), buffer.get(start..end)) {
                *slot = cell(bytes, lookup);
            }
        });
}
