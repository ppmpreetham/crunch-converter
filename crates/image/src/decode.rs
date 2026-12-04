use std::io::Cursor;

use crunch_core::{BoxError, Format};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use hayro_jpeg2000::DecodeSettings;
use heic::{DecoderConfig, PixelLayout};
use icns::{IconFamily, PixelFormat};
use image::{DynamicImage, ImageFormat, RgbImage, RgbaImage};
use jxl_oxide::integration::JxlDecoder;
use psd::Psd;
use rawler::decoders::RawDecodeParams;
use rawler::imgop::develop::RawDevelop;
use rawler::rawsource::RawSource;

use super::config::PDF_SCALE;
use super::pcd::photo_cd;
use super::xcf::gimp;

#[derive(Clone, Copy)]
pub enum Source {
    Native(ImageFormat),
    JpegXl,
    Heic,
    Jpeg2000,
    Camera,
    Photoshop,
    AppleIcon,
    Paintbrush,
    Pdf,
    PhotoCd,
    Gimp,
}

pub fn source(format: Format) -> Option<Source> {
    ImageFormat::from_extension(format.extension())
        .filter(ImageFormat::reading_enabled)
        .map(Source::Native)
        .or(match format {
            Format::Jxl => Some(Source::JpegXl),
            Format::Heic => Some(Source::Heic),
            Format::Jpeg2000 => Some(Source::Jpeg2000),
            Format::Psd => Some(Source::Photoshop),
            Format::Icns => Some(Source::AppleIcon),
            Format::Pcx => Some(Source::Paintbrush),
            Format::Pdf | Format::Ai => Some(Source::Pdf),
            Format::Pcd => Some(Source::PhotoCd),
            Format::Xcf => Some(Source::Gimp),
            Format::ThreeFr
            | Format::Arw
            | Format::Cr2
            | Format::Cr3
            | Format::Crw
            | Format::Dcr
            | Format::Dng
            | Format::Erf
            | Format::Iiq
            | Format::Kdc
            | Format::Mos
            | Format::Mrw
            | Format::Nef
            | Format::Nrw
            | Format::Orf
            | Format::Pef
            | Format::Raf
            | Format::Raw
            | Format::Rw2
            | Format::Srw
            | Format::X3f => Some(Source::Camera),
            _ => None,
        })
}

pub fn decode(input: &[u8], source: Source) -> Result<DynamicImage, BoxError> {
    match source {
        Source::Native(format) => Ok(image::load_from_memory_with_format(input, format)?),
        Source::JpegXl => Ok(DynamicImage::from_decoder(JxlDecoder::new(Cursor::new(
            input,
        ))?)?),
        Source::Heic => {
            let output = DecoderConfig::new().decode(input, PixelLayout::Rgba8)?;
            rgba(output.width, output.height, output.data)
        }
        Source::Jpeg2000 => Ok(DynamicImage::from_decoder(hayro_jpeg2000::Image::new(
            input,
            &DecodeSettings::default(),
        )?)?),
        Source::Camera => develop(input),
        Source::Photoshop => {
            let psd = Psd::from_bytes(input)?;
            rgba(psd.width(), psd.height(), psd.rgba())
        }
        Source::AppleIcon => apple_icon(input),
        Source::Paintbrush => paintbrush(input),
        Source::Pdf => first_page(input),
        Source::PhotoCd => photo_cd(input),
        Source::Gimp => gimp(input),
    }
}

fn rgba(width: u32, height: u32, data: Vec<u8>) -> Result<DynamicImage, BoxError> {
    Ok(RgbaImage::from_raw(width, height, data)
        .ok_or("the pixel data does not match the image size")?
        .into())
}

fn develop(input: &[u8]) -> Result<DynamicImage, BoxError> {
    let raw = rawler::decode(
        &RawSource::new_from_slice(input),
        &RawDecodeParams::default(),
    )?;
    Ok(RawDevelop::default()
        .develop_intermediate(&raw)?
        .to_dynamic_image()
        .ok_or("the raw image has no pixels")?)
}

fn apple_icon(input: &[u8]) -> Result<DynamicImage, BoxError> {
    let family = IconFamily::read(input)?;
    let icon = family
        .available_icons()
        .into_iter()
        .max_by_key(|icon| icon.pixel_width())
        .ok_or("the icon file is empty")?;
    let image = family
        .get_icon_with_type(icon)?
        .convert_to(PixelFormat::RGBA);
    rgba(image.width(), image.height(), image.into_data().into_vec())
}

fn paintbrush(input: &[u8]) -> Result<DynamicImage, BoxError> {
    let mut reader = pcx::Reader::from_mem(input)?;
    let (width, height) = reader.dimensions();
    let mut pixels = vec![0; usize::from(width) * usize::from(height) * 3];
    reader.read_rgb_pixels(&mut pixels)?;
    Ok(RgbImage::from_raw(width.into(), height.into(), pixels)
        .ok_or("the pixel data does not match the image size")?
        .into())
}

fn first_page(input: &[u8]) -> Result<DynamicImage, BoxError> {
    let pdf = Pdf::new(input.to_vec()).map_err(|error| format!("{error:?}"))?;
    let page = pdf.pages().first().ok_or("the pdf has no pages")?;
    let pixmap = render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: PDF_SCALE,
            y_scale: PDF_SCALE,
            bg_color: WHITE,
        },
    );
    rgba(
        pixmap.width().into(),
        pixmap.height().into(),
        pixmap.take_rgba8(ImageAlphaType::Alpha),
    )
}
