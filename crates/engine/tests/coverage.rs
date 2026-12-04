use crunch_engine::{Engine, engines, targets};
use crunch_testing::{Format, insta};
use strum::IntoEnumIterator;

fn line(from: Format) -> String {
    let (native, ffmpeg): (Vec<Format>, Vec<Format>) =
        targets(from).partition(|&to| engines(from, to).next() == Some(Engine::Native));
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
    let license = if cfg!(feature = "gpl") { "gpl" } else { "mit" };
    insta::with_settings!({ snapshot_suffix => license }, {
        insta::assert_snapshot!(Format::iter().map(line).collect::<Vec<_>>().join("\n"));
    });
}
