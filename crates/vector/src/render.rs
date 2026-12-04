use crunch_core::BoxError;
use image::{DynamicImage, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};
use svg2pdf::{ConversionOptions, PageOptions};

use super::config::MIN_RASTER_SIDE;

pub fn raster(svg: &[u8]) -> Result<DynamicImage, BoxError> {
    let tree = Tree::from_data(svg, &Options::default())?;
    let size = tree.size();
    let scale = (MIN_RASTER_SIDE / size.width().max(size.height())).max(1.0);
    let size = size
        .to_int_size()
        .scale_by(scale)
        .ok_or("the drawing has no area")?;
    let mut pixmap = Pixmap::new(size.width(), size.height()).ok_or("the drawing is too large")?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let pixels = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    Ok(RgbaImage::from_raw(size.width(), size.height(), pixels)
        .ok_or("the pixel data does not match the drawing size")?
        .into())
}

pub fn pdf(svg: &[u8]) -> Result<Vec<u8>, BoxError> {
    let tree = Tree::from_data(svg, &Options::default())?;
    Ok(
        svg2pdf::to_pdf(&tree, ConversionOptions::default(), PageOptions::default())
            .map_err(|error| format!("{error:?}"))?,
    )
}
