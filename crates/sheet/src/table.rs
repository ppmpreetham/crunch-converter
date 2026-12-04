use std::iter::repeat_n;

use calamine::Data;

pub struct Table {
    pub name: String,
    pub width: usize,
    pub cells: Vec<Data>,
}

impl Table {
    pub fn from_rows(name: String, rows: Vec<Vec<Data>>) -> Self {
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        let cells = rows
            .into_iter()
            .flat_map(|row| {
                let padding = width - row.len();
                row.into_iter().chain(repeat_n(Data::Empty, padding))
            })
            .collect();
        Self { name, width, cells }
    }

    pub fn rows(&self) -> impl Iterator<Item = &[Data]> {
        self.cells.chunks(self.width.max(1))
    }
}

pub fn parse_cell(text: &str) -> Data {
    text.parse()
        .map(Data::Int)
        .or_else(|_| text.parse().map(Data::Float))
        .unwrap_or_else(|_| Data::String(text.to_owned()))
}

pub fn markdown(tables: &[Table]) -> String {
    tables.iter().fold(String::new(), |mut markdown, table| {
        markdown.push_str("## ");
        markdown.push_str(&table.name);
        markdown.push_str("\n\n");
        table.rows().enumerate().for_each(|(index, row)| {
            push_row(&mut markdown, row.iter().map(ToString::to_string));
            if index == 0 {
                push_row(&mut markdown, repeat_n("---".to_owned(), row.len()));
            }
        });
        markdown.push('\n');
        markdown
    })
}

fn push_row(markdown: &mut String, cells: impl Iterator<Item = String>) {
    markdown.push('|');
    cells.for_each(|cell| {
        markdown.push(' ');
        markdown.push_str(&cell.replace('|', "\\|").replace('\n', " "));
        markdown.push_str(" |");
    });
    markdown.push('\n');
}
