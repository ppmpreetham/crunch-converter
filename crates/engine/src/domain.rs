use crunch_core::{ConvertError, Format};
use strum::{EnumIter, IntoEnumIterator, IntoStaticStr};

#[derive(Clone, Copy, Debug, PartialEq, Eq, EnumIter, IntoStaticStr)]
#[strum(serialize_all = "lowercase")]
pub enum Domain {
    #[cfg(feature = "document")]
    Document,
    #[cfg(feature = "sheet")]
    Sheet,
    #[cfg(feature = "image")]
    Image,
    #[cfg(feature = "vector")]
    Vector,
    #[cfg(feature = "archive")]
    Archive,
    #[cfg(feature = "font")]
    Font,
    #[cfg(feature = "audio")]
    Audio,
}

impl Domain {
    fn handles(self, from: Format, to: Format) -> bool {
        match self {
            #[cfg(feature = "document")]
            Self::Document => crunch_document::reads(from) && crunch_document::writes(to),
            #[cfg(feature = "sheet")]
            Self::Sheet => crunch_sheet::reads(from) && crunch_sheet::writes(to),
            #[cfg(feature = "image")]
            Self::Image => crunch_image::reads(from) && crunch_image::writes(to),
            #[cfg(feature = "vector")]
            Self::Vector => crunch_vector::reads(from) && crunch_vector::writes(to),
            #[cfg(feature = "archive")]
            Self::Archive => crunch_archive::reads(from) && crunch_archive::writes(to),
            #[cfg(feature = "font")]
            Self::Font => crunch_font::reads(from) && crunch_font::writes(to),
            #[cfg(feature = "audio")]
            Self::Audio => crunch_audio::reads(from) && crunch_audio::writes(to),
        }
    }

    pub fn convert(self, input: &[u8], from: Format, to: Format) -> Result<Vec<u8>, ConvertError> {
        match self {
            #[cfg(feature = "document")]
            Self::Document => crunch_document::convert(input, from, to),
            #[cfg(feature = "sheet")]
            Self::Sheet => crunch_sheet::convert(input, from, to),
            #[cfg(feature = "image")]
            Self::Image => crunch_image::convert(input, from, to),
            #[cfg(feature = "vector")]
            Self::Vector => crunch_vector::convert(input, from, to),
            #[cfg(feature = "archive")]
            Self::Archive => crunch_archive::convert(input, from, to),
            #[cfg(feature = "font")]
            Self::Font => crunch_font::convert(input, from, to),
            #[cfg(feature = "audio")]
            Self::Audio => crunch_audio::convert(input, from, to),
        }
    }
}

pub fn find(from: Format, to: Format) -> Option<Domain> {
    Domain::iter().find(|domain| domain.handles(from, to))
}
