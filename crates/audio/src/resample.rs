use std::borrow::Cow;

use crunch_core::BoxError;

pub fn linear(
    samples: &[i16],
    from: u32,
    to: u32,
    limit: usize,
) -> Result<Cow<'_, [i16]>, BoxError> {
    if from == 0 || to == 0 {
        return Err("a sample rate is zero".into());
    }
    let length = u64::try_from(samples.len())? * u64::from(to) / u64::from(from);
    if length > u64::try_from(limit)? {
        return Err("the rendered audio is too long".into());
    }
    if from == to {
        return Ok(Cow::Borrowed(samples));
    }
    (0..length)
        .map(|step| interpolate(samples, step * u64::from(from), u64::from(to)))
        .collect::<Result<Vec<_>, _>>()
        .map(Cow::Owned)
}

fn interpolate(samples: &[i16], position: u64, to: u64) -> Result<i16, BoxError> {
    let index = usize::try_from(position / to)?;
    let before = *samples
        .get(index)
        .ok_or("a resampled position is out of range")?;
    let after = samples.get(index + 1).copied().unwrap_or(before);
    let fraction = i64::try_from(position % to)?;
    let slope = i64::from(after) - i64::from(before);
    Ok(i16::try_from(
        i64::from(before) + slope * fraction / i64::try_from(to)?,
    )?)
}
