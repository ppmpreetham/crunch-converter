use miniz_oxide::deflate::{CompressionLevel, compress_to_vec_zlib};
use pdf_writer::writers::Resources;
use pdf_writer::{Content, Filter, Name, Pdf, Rect, Ref};

use super::config::{CATALOG_ID, ENCODING, FIRST_FREE_ID, PAGE_TREE_ID};

pub struct Sheet {
    pdf: Pdf,
    pages: Vec<Ref>,
    next_id: i32,
}

impl Sheet {
    pub fn new() -> Self {
        Self {
            pdf: Pdf::new(),
            pages: Vec::new(),
            next_id: FIRST_FREE_ID,
        }
    }

    pub fn add_font(&mut self, base: Name<'_>) -> Ref {
        let id = self.reserve();
        self.pdf
            .type1_font(id)
            .base_font(base)
            .encoding_predefined(Name(ENCODING));
        id
    }

    pub fn add_image(&mut self, (width, height): (u16, u16), rgb: &[u8]) -> Ref {
        let id = self.reserve();
        let data = compress_to_vec_zlib(rgb, CompressionLevel::DefaultLevel as u8);
        let mut image = self.pdf.image_xobject(id, &data);
        image.filter(Filter::FlateDecode);
        image
            .width(i32::from(width))
            .height(i32::from(height))
            .bits_per_component(8)
            .color_space()
            .device_rgb();
        id
    }

    fn reserve(&mut self) -> Ref {
        self.next_id += 1;
        Ref::new(self.next_id - 1)
    }

    pub fn add_page(
        &mut self,
        (width, height): (f32, f32),
        content: Content,
        resources: impl FnOnce(Resources<'_>),
    ) {
        let (page_id, content_id) = (self.reserve(), self.reserve());
        let mut page = self.pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, width, height))
            .parent(Ref::new(PAGE_TREE_ID))
            .contents(content_id);
        resources(page.resources());
        drop(page);
        self.pdf.stream(content_id, &content.finish());
        self.pages.push(page_id);
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.pdf
            .catalog(Ref::new(CATALOG_ID))
            .pages(Ref::new(PAGE_TREE_ID));
        self.pdf
            .pages(Ref::new(PAGE_TREE_ID))
            .count(i32::try_from(self.pages.len()).unwrap_or(i32::MAX))
            .kids(self.pages);
        self.pdf.finish()
    }
}
