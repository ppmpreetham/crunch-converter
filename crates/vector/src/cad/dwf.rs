use std::str;

use crunch_core::{BoxError, Format};

use crate::config::MAX_NESTING;
use crate::package::{Archive, Element, parse_xml, xps};
use crate::svg::{image_format, thumbnail};

const HEADER: &[u8] = b"(DWF V";
const HEADER_SIZE: usize = 12;
const PACKAGE_MAJOR: u32 = 6;
const MANIFEST: &str = "manifest.xml";
const ROLES: [&str; 2] = ["thumbnail", "preview"];

fn major(input: &[u8]) -> Option<u32> {
    let text = str::from_utf8(input.get(HEADER.len()..HEADER.len() + 2)?).ok()?;
    text.parse().ok()
}

fn described_format(name: &str, mime: Option<&str>) -> Option<Format> {
    match mime {
        Some("image/png") => Some(Format::Png),
        Some("image/jpeg" | "image/jpg") => Some(Format::Jpeg),
        _ => image_format(name),
    }
}

fn described_images(archive: &mut Archive<'_>) -> Vec<(String, Format)> {
    let mut found = Vec::new();
    let parts: Vec<String> = archive
        .names()
        .into_iter()
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            lower.ends_with(MANIFEST) || lower.ends_with("descriptor.xml")
        })
        .collect();
    for part in parts {
        let Ok(root) = archive
            .read_text(&part)
            .map_err(|_| ())
            .and_then(|text| parse_xml(&text).map_err(|_| ()))
        else {
            continue;
        };
        collect(&root, &mut found, 0);
    }
    found
}

fn collect(element: &Element, found: &mut Vec<(String, Format)>, depth: usize) {
    if depth > MAX_NESTING {
        return;
    }
    if let (Some(role), Some(href)) = (element.attribute("role"), element.attribute("href"))
        && ROLES.contains(&role)
        && let Some(format) = described_format(href, element.attribute("mime"))
    {
        found.push((href.to_owned(), format));
    }
    element
        .elements()
        .for_each(|child| collect(child, found, depth + 1));
}

fn package_thumbnail(archive: &mut Archive<'_>) -> Result<Vec<u8>, BoxError> {
    let mut candidates = described_images(archive);
    candidates.extend(
        archive
            .names()
            .into_iter()
            .filter_map(|name| image_format(&name).map(|format| (name, format))),
    );
    for (name, format) in candidates {
        if let Ok(svg) = archive
            .read(&name)
            .and_then(|bytes| thumbnail(&bytes, format))
        {
            return Ok(svg);
        }
    }
    Err("the DWF package has no thumbnail or preview image".into())
}

pub fn to_svg(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    if input.starts_with(HEADER) {
        if major(input).is_none_or(|major| major < PACKAGE_MAJOR) {
            return Err(
                "DWF files older than version 6 (a single W2D stream) are not supported".into(),
            );
        }
        let package = input.get(HEADER_SIZE..).unwrap_or_default();
        let mut archive = Archive::open(package).or_else(|_| Archive::open(input))?;
        return package_thumbnail(&mut archive);
    }
    xps::to_svg(input).or_else(|error| {
        let mut archive = Archive::open(input)?;
        package_thumbnail(&mut archive).map_err(|_| error)
    })
}
