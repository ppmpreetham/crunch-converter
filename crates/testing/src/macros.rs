/// declares a snapshot test that runs an indented source literal through a chain of
/// conversions and stores the final output, with the source text as the snapshot description.
///
/// `snapshot!(name, crunch_document::convert, Markdown -> Docx -> Markdown, "...")`
#[macro_export]
macro_rules! snapshot {
    ($name:ident, $convert:path, $from:ident $(-> $to:ident)+, $source:literal) => {
        #[test]
        fn $name() {
            let source = $crate::indoc!($source);
            let output = $crate::chain(
                source.as_bytes(),
                $convert,
                &[$crate::Format::$from $(, $crate::Format::$to)+],
            );
            $crate::insta::with_settings!({ description => source, omit_expression => true }, {
                $crate::insta::assert_snapshot!(output);
            });
        }
    };
}
