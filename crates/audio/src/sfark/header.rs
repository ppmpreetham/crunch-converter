use std::iter::once;
use std::ops::ControlFlow;

use crunch_core::BoxError;

use super::checksum::adler32;
use crate::le::u32_at;

const SIGNATURE: &[u8] = b"sfArk";
const SIGNATURE_AT: usize = 26;
const FLAGS_AT: usize = 0;
const ORIGINAL_SIZE_AT: usize = 4;
const FILE_CHECK_AT: usize = 12;
const HEADER_CHECK_AT: usize = 16;
const VERSION_NEEDED_AT: usize = 20;
const METHOD_AT: usize = 31;
const AUDIO_START_AT: usize = 34;
const POST_AUDIO_START_AT: usize = 38;
const NAME_AT: usize = 42;
const NAME_MAX: usize = 255;
const MAX_OFFSET: usize = 128 * 1024;
const SUPPORTED_VERSION: u8 = 30;
const FIRST_V2_METHOD: u8 = 3;
const TURBO: u8 = 4;
const FAST: u8 = 5;
const STANDARD: u8 = 6;
const MAX: u8 = 7;

#[derive(Clone, Copy)]
pub enum Method {
    Turbo,
    Fast,
    Standard,
    Max,
}

pub struct Header {
    pub flags: u32,
    pub original_size: u32,
    pub file_check: u32,
    pub method: Method,
    pub audio_start: u32,
    pub post_audio_start: u32,
    pub data_start: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Miss {
    Absent,
    Corrupt,
    Version1,
}

struct Candidate<'a> {
    offset: usize,
    bytes: &'a [u8],
}

impl Header {
    pub fn find(input: &[u8]) -> Result<Self, BoxError> {
        let found = once(0)
            .chain((1..MAX_OFFSET).rev())
            .try_fold(Miss::Absent, |worst, offset| match probe(input, offset) {
                Ok(candidate) => ControlFlow::Break(candidate),
                Err(miss) => ControlFlow::Continue(worst.max(miss)),
            });
        match found {
            ControlFlow::Break(candidate) => Self::parse(&candidate),
            ControlFlow::Continue(Miss::Version1) => {
                Err("sfArk version 1 files are not supported, only sfArk version 2".into())
            }
            ControlFlow::Continue(Miss::Corrupt) => Err("the sfArk header checksum fails".into()),
            ControlFlow::Continue(Miss::Absent) => Err("the file has no sfArk header".into()),
        }
    }

    fn parse(candidate: &Candidate<'_>) -> Result<Self, BoxError> {
        let bytes = candidate.bytes;
        let field = |at| u32_at(bytes, at).ok_or("the sfArk header is truncated");
        if bytes
            .get(VERSION_NEEDED_AT)
            .is_some_and(|needed| *needed > SUPPORTED_VERSION)
        {
            return Err("the sfArk file needs a newer decompressor".into());
        }
        Ok(Self {
            flags: field(FLAGS_AT)?,
            original_size: field(ORIGINAL_SIZE_AT)?,
            file_check: field(FILE_CHECK_AT)?,
            method: method(bytes.get(METHOD_AT).copied().unwrap_or_default())?,
            audio_start: field(AUDIO_START_AT)?,
            post_audio_start: field(POST_AUDIO_START_AT)?,
            data_start: candidate.offset + bytes.len(),
        })
    }
}

fn probe(input: &[u8], offset: usize) -> Result<Candidate<'_>, Miss> {
    let base = input.get(offset..).ok_or(Miss::Absent)?;
    if base.get(SIGNATURE_AT..SIGNATURE_AT + SIGNATURE.len()) != Some(SIGNATURE) {
        return Err(Miss::Absent);
    }
    if base
        .get(METHOD_AT)
        .is_some_and(|method| *method < FIRST_V2_METHOD)
    {
        return Err(Miss::Version1);
    }
    let name = base
        .get(NAME_AT..)
        .unwrap_or_default()
        .iter()
        .take(NAME_MAX)
        .position(|byte| *byte == 0)
        .unwrap_or(NAME_MAX);
    let bytes = base.get(..NAME_AT + name + 1).ok_or(Miss::Corrupt)?;
    let stored = u32_at(bytes, HEADER_CHECK_AT).ok_or(Miss::Corrupt)?;
    let (before, after) = bytes
        .split_at_checked(HEADER_CHECK_AT)
        .ok_or(Miss::Corrupt)?;
    let check = adler32(
        adler32(adler32(0, before), &[0; 4]),
        after.get(4..).unwrap_or_default(),
    );
    (check == stored)
        .then_some(Candidate { offset, bytes })
        .ok_or(Miss::Corrupt)
}

fn method(byte: u8) -> Result<Method, BoxError> {
    match byte {
        TURBO => Ok(Method::Turbo),
        FAST => Ok(Method::Fast),
        STANDARD => Ok(Method::Standard),
        MAX => Ok(Method::Max),
        other => Err(format!("sfArk compression method {other} is not supported").into()),
    }
}
