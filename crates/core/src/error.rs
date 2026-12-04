use miette::Diagnostic;
use thiserror::Error;

use super::Format;

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, Error, Diagnostic)]
pub enum ConvertError {
    #[error("no converter turns {from} into {to}")]
    #[diagnostic(
        code(crunch::unsupported),
        help("pick one of the targets listed for {from}")
    )]
    Unsupported { from: Format, to: Format },
    #[error("{from} to {to} runs in ffmpeg, not in the native engine")]
    #[diagnostic(code(crunch::external), help("send this file to the ffmpeg worker"))]
    External { from: Format, to: Format },
    #[error("cannot read the {format} input")]
    #[diagnostic(
        code(crunch::read),
        help("make sure the file is a valid {format} file")
    )]
    Read {
        format: Format,
        #[source]
        source: BoxError,
    },
    #[error("cannot write the {format} output")]
    #[diagnostic(code(crunch::write))]
    Write {
        format: Format,
        #[source]
        source: BoxError,
    },
}

impl ConvertError {
    pub fn read(format: Format) -> impl FnOnce(BoxError) -> Self {
        move |source| Self::Read { format, source }
    }

    pub fn write(format: Format) -> impl FnOnce(BoxError) -> Self {
        move |source| Self::Write { format, source }
    }
}
