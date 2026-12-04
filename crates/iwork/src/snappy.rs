use crunch_core::BoxError;

use crate::config::MAX_OUTPUT;
use crate::protobuf::varint;

const LITERAL: u8 = 0;
const COPY_ONE: u8 = 1;
const COPY_TWO: u8 = 2;
const SHORT_LITERAL: usize = 60;

pub fn decompress(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let (length, mut position) = varint(input, 0).ok_or("the snappy length is truncated")?;
    let length = usize::try_from(length)?;
    if length > MAX_OUTPUT {
        return Err("the snappy chunk is too large".into());
    }
    let mut output = Vec::with_capacity(length);
    while let Some(&tag) = input.get(position) {
        position = if tag & 3 == LITERAL {
            literal(input, position, &mut output)?
        } else {
            copy(input, position, &mut output)?
        };
        if output.len() > length {
            return Err("the snappy chunk overflows its length".into());
        }
    }
    if output.len() == length {
        Ok(output)
    } else {
        Err("the snappy chunk is shorter than its length".into())
    }
}

fn literal(input: &[u8], position: usize, output: &mut Vec<u8>) -> Result<usize, BoxError> {
    let short = usize::from(input.get(position).ok_or("the literal is truncated")? >> 2);
    let (length, start) = if short < SHORT_LITERAL {
        (short + 1, position + 1)
    } else {
        let width = short - SHORT_LITERAL + 1;
        let bytes = input
            .get(position + 1..position + 1 + width)
            .ok_or("the literal length is truncated")?;
        (little_endian(bytes)? + 1, position + 1 + width)
    };
    output.extend_from_slice(
        input
            .get(start..start + length)
            .ok_or("the literal is truncated")?,
    );
    Ok(start + length)
}

fn copy(input: &[u8], position: usize, output: &mut Vec<u8>) -> Result<usize, BoxError> {
    let tag = *input.get(position).ok_or("the copy is truncated")?;
    let (length, offset, next) = match tag & 3 {
        COPY_ONE => {
            let low = *input.get(position + 1).ok_or("the copy is truncated")?;
            (
                usize::from((tag >> 2) & 7) + 4,
                (usize::from(tag >> 5) << 8) | usize::from(low),
                position + 2,
            )
        }
        kind => {
            let width = if kind == COPY_TWO { 2 } else { 4 };
            let bytes = input
                .get(position + 1..position + 1 + width)
                .ok_or("the copy offset is truncated")?;
            (
                usize::from(tag >> 2) + 1,
                little_endian(bytes)?,
                position + 1 + width,
            )
        }
    };
    let start = output
        .len()
        .checked_sub(offset)
        .filter(|_| offset > 0)
        .ok_or("the copy offset is out of range")?;
    (start..start + length).try_for_each(|index| {
        let byte = *output.get(index).ok_or("the copy is out of range")?;
        output.push(byte);
        Ok::<(), BoxError>(())
    })?;
    Ok(next)
}

fn little_endian(bytes: &[u8]) -> Result<usize, BoxError> {
    Ok(usize::try_from(
        bytes
            .iter()
            .rev()
            .fold(0_u32, |value, &byte| (value << 8) | u32::from(byte)),
    )?)
}
