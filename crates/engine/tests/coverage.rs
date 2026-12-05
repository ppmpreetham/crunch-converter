use crunch_engine::{Route, routes, targets};
use crunch_testing::{Format, insta};
use strum::IntoEnumIterator;

fn line(from: Format) -> String {
    let (native, ffmpeg): (Vec<Format>, Vec<Format>) =
        targets(from).partition(|&to| matches!(routes(from, to).next(), Some(Route::Native(_))));
    let names = |formats: &[Format]| {
        formats
            .iter()
            .map(|format| format.extension())
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!(
        "{} [{}]\n  native: {}\n  ffmpeg: {}",
        from.extension(),
        from.category(),
        names(&native),
        names(&ffmpeg)
    )
}

#[test]
fn support_matrix() {
    insta::assert_snapshot!(Format::iter().map(line).collect::<Vec<_>>().join("\n"));
}
