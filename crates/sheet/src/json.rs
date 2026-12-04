use calamine::Data;
use crunch_core::BoxError;
use serde_json::{Map, Value};

use super::table::{Table, parse_cell};

pub fn read(input: &[u8]) -> Result<Vec<Table>, BoxError> {
    let Value::Array(items) = serde_json::from_slice(input)? else {
        return Err("the json root must be an array".into());
    };
    let header: Vec<String> = items
        .iter()
        .filter_map(Value::as_object)
        .flat_map(Map::keys)
        .fold(Vec::new(), |mut keys, key| {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
            keys
        });
    let header_row =
        (!header.is_empty()).then(|| header.iter().map(|key| Data::String(key.clone())).collect());
    let rows = header_row
        .into_iter()
        .chain(items.iter().map(|item| row(item, &header)))
        .collect();
    Ok(vec![Table::from_rows("Sheet1".to_owned(), rows)])
}

fn row(item: &Value, header: &[String]) -> Vec<Data> {
    match item {
        Value::Array(values) => values.iter().map(cell).collect(),
        Value::Object(fields) => header
            .iter()
            .map(|key| fields.get(key).map_or(Data::Empty, cell))
            .collect(),
        other => vec![cell(other)],
    }
}

fn cell(value: &Value) -> Data {
    match value {
        Value::Null => Data::Empty,
        Value::Bool(flag) => Data::Bool(*flag),
        Value::Number(number) => number.as_f64().map_or(Data::Empty, Data::Float),
        Value::String(text) => parse_cell(text),
        other => Data::String(other.to_string()),
    }
}

pub fn write(tables: &[Table]) -> Result<Vec<u8>, BoxError> {
    let sheets: Map<String, Value> = tables
        .iter()
        .map(|table| {
            let rows = table
                .rows()
                .map(|row| row.iter().map(value).collect())
                .collect();
            (table.name.clone(), Value::Array(rows))
        })
        .collect();
    Ok(serde_json::to_vec_pretty(&sheets)?)
}

fn value(cell: &Data) -> Value {
    match cell {
        Data::Empty => Value::Null,
        Data::Bool(flag) => Value::Bool(*flag),
        Data::Int(number) => Value::from(*number),
        Data::Float(number) => Value::from(*number),
        other => Value::String(other.to_string()),
    }
}
