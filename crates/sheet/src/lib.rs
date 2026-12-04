mod config;
mod delimited;
mod excel;
mod json;
mod numbers;
mod sdc;
mod table;

use crunch_core::{BoxError, ConvertError, Format};

use table::Table;

#[derive(Clone, Copy)]
enum Source {
    Office,
    Delimited(u8),
    Json,
    Numbers,
    StarCalc,
}

#[derive(Clone, Copy)]
enum Sink {
    Delimited(u8),
    Excel,
    Json,
    Document(Format),
}

fn source(format: Format) -> Option<Source> {
    match format {
        Format::Xlsx | Format::Xls | Format::Xlsb | Format::Ods | Format::Et => {
            Some(Source::Office)
        }
        Format::Csv => Some(Source::Delimited(b',')),
        Format::Tsv => Some(Source::Delimited(b'\t')),
        Format::Json => Some(Source::Json),
        Format::Numbers => Some(Source::Numbers),
        Format::Sdc => Some(Source::StarCalc),
        _ => None,
    }
}

fn sink(format: Format) -> Option<Sink> {
    match format {
        Format::Csv => Some(Sink::Delimited(b',')),
        Format::Tsv => Some(Sink::Delimited(b'\t')),
        Format::Xlsx => Some(Sink::Excel),
        Format::Json => Some(Sink::Json),
        other => crunch_document::writes(other).then_some(Sink::Document(other)),
    }
}

#[must_use]
pub fn reads(format: Format) -> bool {
    source(format).is_some()
}

#[must_use]
pub fn writes(format: Format) -> bool {
    sink(format).is_some()
}

pub fn convert(input: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
    let (Some(source), Some(sink)) = (source(from), sink(to)) else {
        return Err(ConvertError::Unsupported { from, to });
    };
    let tables = read(input, source).map_err(ConvertError::read(from))?;
    write(&tables, sink).map_err(ConvertError::write(to))
}

fn read(input: &[u8], source: Source) -> Result<Vec<Table>, BoxError> {
    match source {
        Source::Office => excel::read(input),
        Source::Delimited(delimiter) => delimited::read(input, delimiter),
        Source::Json => json::read(input),
        Source::Numbers => numbers::read(input),
        Source::StarCalc => sdc::read(input),
    }
}

fn write(tables: &[Table], sink: Sink) -> Result<Vec<u8>, BoxError> {
    match sink {
        Sink::Delimited(delimiter) => delimited::write(
            tables.first().ok_or("the workbook has no sheets")?,
            delimiter,
        ),
        Sink::Excel => excel::write(tables),
        Sink::Json => json::write(tables),
        Sink::Document(format) => crunch_document::write(&table::markdown(tables), format),
    }
}
