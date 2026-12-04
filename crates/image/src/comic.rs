use crunch_archive::{Entries, unpack};
use crunch_core::{BoxError, Format};
use crunch_pdf::from_pictures;
use image::DynamicImage;

use super::config::COMIC_ORDER_FILE;
use super::decode::{Source, decode, source};
use super::djvu;
use super::encode::picture;

#[derive(Clone, Copy)]
pub enum Book {
    Comic(Format),
    Collection,
    Djvu,
}

pub fn book(format: Format) -> Option<Book> {
    match format {
        Format::Cbz | Format::Cbr => Some(Book::Comic(format)),
        Format::Cbc => Some(Book::Collection),
        Format::Djvu => Some(Book::Djvu),
        _ => None,
    }
}

pub fn cover(input: &[u8], book: Book) -> Result<DynamicImage, BoxError> {
    if let Book::Djvu = book {
        return djvu::first_page(input);
    }
    let volumes = volumes(input, book)?;
    let (_, data, source) = pages(&volumes)
        .into_iter()
        .next()
        .ok_or("the comic has no pages")?;
    decode(data, source)
}

pub fn to_pdf(input: &[u8], book: Book) -> Result<Vec<u8>, BoxError> {
    if let Book::Djvu = book {
        return from_pictures(djvu::pages(input)?.map(|page| picture(&page?)));
    }
    let volumes = volumes(input, book)?;
    from_pictures(
        pages(&volumes)
            .into_iter()
            .map(|(_, data, source)| picture(&decode(data, source)?)),
    )
}

fn volumes(input: &[u8], book: Book) -> Result<Vec<Entries>, BoxError> {
    match book {
        Book::Comic(format) => Ok(vec![unpack(input, format)?]),
        Book::Collection => collection(input),
        Book::Djvu => Ok(Vec::new()),
    }
}

fn collection(input: &[u8]) -> Result<Vec<Entries>, BoxError> {
    let entries = unpack(input, Format::Zip)?;
    let order = entries
        .iter()
        .find(|(name, _)| base_name(name).eq_ignore_ascii_case(COMIC_ORDER_FILE))
        .map(|(_, data)| String::from_utf8_lossy(data).into_owned())
        .unwrap_or_default();
    let listed: Vec<&str> = order
        .lines()
        .filter_map(|line| line.split(':').next())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    let mut comics: Vec<(&str, &[u8], Format)> = entries
        .iter()
        .filter_map(|(name, data)| {
            let format = Format::from_file_name(name)
                .filter(|format| matches!(format, Format::Cbz | Format::Cbr))?;
            Some((name, data, format))
        })
        .collect();
    comics.sort_unstable_by_key(|(name, _, _)| {
        let rank = listed
            .iter()
            .position(|listed| *listed == *name || *listed == base_name(name))
            .unwrap_or(usize::MAX);
        (rank, *name)
    });
    comics
        .into_iter()
        .map(|(_, data, format)| Ok(unpack(data, format)?))
        .collect()
}

fn base_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

fn pages(volumes: &[Entries]) -> Vec<(&str, &[u8], Source)> {
    volumes.iter().flat_map(volume_pages).collect()
}

fn volume_pages(entries: &Entries) -> Vec<(&str, &[u8], Source)> {
    let mut pages: Vec<(&str, &[u8], Source)> = entries
        .iter()
        .filter_map(|(name, data)| {
            Some((name, data, Format::from_file_name(name).and_then(source)?))
        })
        .collect();
    pages.sort_unstable_by_key(|(name, _, _)| *name);
    pages
}
