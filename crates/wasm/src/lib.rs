use std::error::Error;
use std::iter::successors;

use crunch_core::Format;
use serde::{Serialize, Serializer as _};
use serde_wasm_bindgen::Serializer;
use strum::IntoEnumIterator;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsError, JsValue};

#[derive(Serialize)]
struct Entry {
    extension: &'static str,
    category: &'static str,
    convertible: bool,
}

#[derive(Serialize)]
struct Target {
    extension: &'static str,
    category: &'static str,
    engines: Vec<&'static str>,
    arguments: &'static [&'static str],
}

#[wasm_bindgen]
pub fn formats() -> Result<JsValue, JsError> {
    Ok(
        Serializer::new().collect_seq(Format::iter().map(|format| Entry {
            extension: format.extension(),
            category: format.category().into(),
            convertible: crunch_engine::targets(format).next().is_some(),
        }))?,
    )
}

#[wasm_bindgen]
#[must_use]
pub fn detect(file_name: &str) -> Option<String> {
    Format::from_file_name(file_name).map(|format| format.extension().to_owned())
}

#[wasm_bindgen]
pub fn targets(from: &str) -> Result<JsValue, JsError> {
    let from = parse(from)?;
    Ok(
        Serializer::new().collect_seq(crunch_engine::targets(from).map(|to| Target {
            extension: to.extension(),
            category: to.category().into(),
            engines: crunch_engine::engines(from, to).map(Into::into).collect(),
            arguments: crunch_engine::ffmpeg_arguments(to),
        }))?,
    )
}

#[wasm_bindgen]
pub fn convert(input: &[u8], from: &str, to: &str) -> Result<Vec<u8>, JsError> {
    crunch_engine::convert(input, parse(from)?, parse(to)?).map_err(|error| {
        JsError::new(
            &successors(Some(&error as &dyn Error), |error| (*error).source())
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(": "),
        )
    })
}

fn parse(extension: &str) -> Result<Format, JsError> {
    extension
        .parse()
        .map_err(|_| JsError::new(&format!("unknown format: {extension}")))
}
