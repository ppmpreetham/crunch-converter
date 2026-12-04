use crunch_testing::{Format, chain, insta};

fn convert(input: &[u8], from: Format, to: Format) -> String {
    chain(input, crunch_sheet::convert, &[from, to])
}

#[test]
fn numbers_tables_become_csv() {
    insta::assert_snapshot!(convert(
        include_bytes!("fixtures/sample.numbers"),
        Format::Numbers,
        Format::Csv
    ));
}

#[test]
fn numbers_sheets_render_as_markdown() {
    insta::assert_snapshot!(convert(
        include_bytes!("fixtures/sample.numbers"),
        Format::Numbers,
        Format::Markdown
    ));
}
