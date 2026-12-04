use crunch_core::{ConvertError, Format};
use strum::{EnumIter, IntoEnumIterator};

#[derive(Clone, Copy, EnumIter)]
pub enum Domain {
    Document,
    Sheet,
    Image,
    Vector,
    Archive,
    Font,
    Audio,
}

impl Domain {
    fn handles(self, from: Format, to: Format) -> bool {
        match self {
            Self::Document => crunch_document::reads(from) && crunch_document::writes(to),
            Self::Sheet => crunch_sheet::reads(from) && crunch_sheet::writes(to),
            Self::Image => crunch_image::reads(from) && crunch_image::writes(to),
            Self::Vector => crunch_vector::reads(from) && crunch_vector::writes(to),
            Self::Archive => crunch_archive::reads(from) && crunch_archive::writes(to),
            Self::Font => crunch_font::reads(from) && crunch_font::writes(to),
            Self::Audio => crunch_audio::reads(from) && crunch_audio::writes(to),
        }
    }

    pub fn convert(self, input: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
        match self {
            Self::Document => crunch_document::convert(input, from, to),
            Self::Sheet => crunch_sheet::convert(input, from, to),
            Self::Image => crunch_image::convert(input, from, to),
            Self::Vector => crunch_vector::convert(input, from, to),
            Self::Archive => crunch_archive::convert(input, from, to),
            Self::Font => crunch_font::convert(input, from, to),
            Self::Audio => crunch_audio::convert(input, from, to),
        }
    }
}

pub fn find(from: Format, to: Format) -> Option<Domain> {
    Domain::iter().find(|domain| domain.handles(from, to))
}
