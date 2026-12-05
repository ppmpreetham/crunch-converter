use std::io::stdout;

use crunch_core::{Category, Format};
use crunch_engine::{Route, ffmpeg_arguments, routes, targets};
use serde_json::{Map, Value, json};
use strum::IntoEnumIterator;

fn main() -> serde_json::Result<()> {
    serde_json::to_writer(stdout(), &manifest())
}

fn manifest() -> Value {
    json!({
        "categories": Category::iter().map(<&str>::from).collect::<Vec<_>>(),
        "formats": Format::iter().map(|format| json!({
            "extension": format.extension(),
            "category": <&str>::from(format.category()),
            "aliases": format.aliases(),
        })).collect::<Vec<_>>(),
        "routes": Format::iter().map(|from| (from.extension().to_owned(), edges(from))).collect::<Map<_, _>>(),
        "ffmpeg": Format::iter()
            .filter(|format| !ffmpeg_arguments(*format).is_empty())
            .map(|format| (format.extension().to_owned(), json!(ffmpeg_arguments(format))))
            .collect::<Map<_, _>>(),
    })
}

fn edges(from: Format) -> Value {
    targets(from)
        .map(|to| {
            let engines: Vec<&str> = routes(from, to).map(engine).collect();
            (to.extension().to_owned(), json!(engines))
        })
        .collect::<Map<_, _>>()
        .into()
}

fn engine(route: Route) -> &'static str {
    match route {
        Route::Native(domain) => domain.into(),
        Route::Ffmpeg => "ffmpeg",
    }
}
