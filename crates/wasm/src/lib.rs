use std::error::Error;
use std::iter::successors;

use crunch_core::Format;
use wasm_bindgen::JsError;
use wasm_bindgen::prelude::wasm_bindgen;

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
