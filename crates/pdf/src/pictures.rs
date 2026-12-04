use pdf_writer::{Content, Name};

use super::config::POINTS_PER_PIXEL;
use super::sheet::Sheet;

const IMAGE_NAME: Name<'static> = Name(b"Im1");

pub struct Picture {
    pub width: u16,
    pub height: u16,
    pub rgb: Vec<u8>,
}

pub fn from_pictures<E>(
    pictures: impl IntoIterator<Item = Result<Picture, E>>,
) -> Result<Vec<u8>, E> {
    Ok(pictures
        .into_iter()
        .try_fold(Sheet::new(), |sheet, picture| {
            Ok(add_picture(sheet, &picture?))
        })?
        .finish())
}

fn add_picture(mut sheet: Sheet, picture: &Picture) -> Sheet {
    let image_id = sheet.add_image((picture.width, picture.height), &picture.rgb);
    let size = (
        f32::from(picture.width) * POINTS_PER_PIXEL,
        f32::from(picture.height) * POINTS_PER_PIXEL,
    );
    let mut content = Content::new();
    content
        .save_state()
        .transform([size.0, 0.0, 0.0, size.1, 0.0, 0.0])
        .x_object(IMAGE_NAME)
        .restore_state();
    sheet.add_page(size, content, |mut resources| {
        resources.x_objects().pair(IMAGE_NAME, image_id);
    });
    sheet
}
