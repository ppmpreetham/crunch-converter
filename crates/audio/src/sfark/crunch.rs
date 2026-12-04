use crunch_core::BoxError;

use super::bits::Bits;

const RAW: i16 = 14;
const SIGNS_ONLY: i16 = -1;
const ALL_ZERO: i16 = -2;
const RAW_BITS: u32 = 16;

pub fn uncrunch(
    bits: &mut Bits<'_>,
    fix: &mut i16,
    buffer: &mut [i16],
    window: usize,
) -> Result<(), BoxError> {
    buffer
        .chunks_mut(window)
        .try_for_each(|chunk| uncrunch_window(bits, fix, chunk))
}

fn uncrunch_window(bits: &mut Bits<'_>, fix: &mut i16, chunk: &mut [i16]) -> Result<(), BoxError> {
    *fix = bits.diff(*fix)?;
    match *fix {
        RAW => chunk.iter_mut().try_for_each(|word| {
            *word = bits.read(RAW_BITS)?.cast_signed();
            Ok(())
        }),
        SIGNS_ONLY => chunk.iter_mut().try_for_each(|word| {
            *word = -i16::from(bits.flag()?);
            Ok(())
        }),
        ALL_ZERO => {
            chunk.fill(0);
            Ok(())
        }
        0..RAW => {
            let shift = u32::try_from(*fix)?;
            chunk
                .iter_mut()
                .try_for_each(|word| -> Result<(), BoxError> {
                    *word = rice(bits, shift)?;
                    Ok(())
                })
        }
        _ => Err("the compressed audio has an invalid bit width".into()),
    }
}

fn rice(bits: &mut Bits<'_>, shift: u32) -> Result<i16, BoxError> {
    let low = bits.read(shift + 1)?;
    let group = u16::try_from(bits.zeros()?)?;
    let magnitude = group << shift | low >> 1;
    Ok(if low & 1 == 1 { !magnitude } else { magnitude }.cast_signed())
}
