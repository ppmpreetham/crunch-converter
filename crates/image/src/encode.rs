use std::io::Cursor;
use std::iter::once;

use crunch_core::{BoxError, Format};
use crunch_pdf::{Picture, from_pictures};
use icns::{IconFamily, PixelFormat};
use image::codecs::avif::AvifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use vtracer::{ColorImage, Config, Session};

use super::config::{AVIF_QUALITY, AVIF_SPEED, ICNS_SIZE, ICO_SIZE, JPEG_QUALITY, PCX_DPI};

#[derive(Clone, Copy)]
pub enum Sink {
    Native(ImageFormat),
    AppleIcon,
    Paintbrush,
    Pdf,
    Svg,
}

pub fn sink(format: Format) -> Option<Sink> {
    ImageFormat::from_extension(format.extension())
        .filter(ImageFormat::writing_enabled)
        .map(Sink::Native)
        .or(match format {
            Format::Icns => Some(Sink::AppleIcon),
            Format::Pcx => Some(Sink::Paintbrush),
            Format::Pdf => Some(Sink::Pdf),
            Format::Svg => Some(Sink::Svg),
            _ => None,
        })
}

pub fn encode(image: &DynamicImage, sink: Sink) -> Result<Vec<u8>, BoxError> {
    match sink {
        Sink::Native(format) => native(image, format),
        Sink::AppleIcon => apple_icon(image),
        Sink::Paintbrush => paintbrush(image),
        Sink::Pdf => from_pictures(once(picture(image))),
        Sink::Svg => {
            let rgba = image.to_rgba8();
            let (width, height) = (rgba.width().try_into()?, rgba.height().try_into()?);
            Ok(Session::new(ColorImage {
                pixels: rgba.into_raw(),
                width,
                height,
            })
            .render_svg(&Config::default())?
            .into_bytes())
        }
    }
}

pub fn picture(image: &DynamicImage) -> Result<Picture, BoxError> {
    let rgb = image.to_rgb8();
    Ok(Picture {
        width: rgb.width().try_into()?,
        height: rgb.height().try_into()?,
        rgb: rgb.into_raw(),
    })
}

fn native(image: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>, BoxError> {
    let mut output = Cursor::new(Vec::new());
    let image = fit(image, format);
    match format {
        ImageFormat::Jpeg => {
            image.write_with_encoder(JpegEncoder::new_with_quality(&mut output, JPEG_QUALITY))?;
        }
        ImageFormat::Avif => image.write_with_encoder(AvifEncoder::new_with_speed_quality(
            &mut output,
            AVIF_SPEED,
            AVIF_QUALITY,
        ))?,
        _ => image.write_to(&mut output, format)?,
    }
    Ok(output.into_inner())
}

fn fit(image: &DynamicImage, format: ImageFormat) -> DynamicImage {
    match format {
        ImageFormat::Jpeg | ImageFormat::Pnm => image.to_rgb8().into(),
        ImageFormat::Farbfeld => image.to_rgba16().into(),
        ImageFormat::Hdr => image.to_rgb32f().into(),
        ImageFormat::OpenExr => image.to_rgba32f().into(),
        ImageFormat::Ico if image.width().max(image.height()) > ICO_SIZE => {
            image.thumbnail(ICO_SIZE, ICO_SIZE).to_rgba8().into()
        }
        _ => image.to_rgba8().into(),
    }
}

fn apple_icon(image: &DynamicImage) -> Result<Vec<u8>, BoxError> {
    let mut family = IconFamily::new();
    family.add_icon(&icns::Image::from_data(
        PixelFormat::RGBA,
        ICNS_SIZE,
        ICNS_SIZE,
        image
            .resize_exact(ICNS_SIZE, ICNS_SIZE, FilterType::Lanczos3)
            .to_rgba8()
            .into_raw(),
    )?)?;
    let mut output = Vec::new();
    family.write(&mut output)?;
    Ok(output)
}

fn paintbrush(image: &DynamicImage) -> Result<Vec<u8>, BoxError> {
    let rgb = image.to_rgb8();
    let mut output = Vec::new();
    let mut writer = pcx::WriterRgb::new(
        &mut output,
        (rgb.width().try_into()?, rgb.height().try_into()?),
        PCX_DPI,
    )?;
    rgb.rows()
        .try_for_each(|row| writer.write_row(&row.flat_map(|pixel| pixel.0).collect::<Vec<_>>()))?;
    writer.finish()?;
    Ok(output)
}
