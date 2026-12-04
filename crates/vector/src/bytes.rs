use crunch_core::BoxError;

pub fn array<const N: usize>(data: &[u8], offset: usize) -> Result<[u8; N], BoxError> {
    let end = offset.checked_add(N).ok_or("an offset overflows")?;
    let bytes = data.get(offset..end).ok_or("the data ends early")?;
    Ok(bytes.try_into()?)
}

pub fn slice(data: &[u8], offset: usize, length: usize) -> Result<&[u8], BoxError> {
    let end = offset.checked_add(length).ok_or("an offset overflows")?;
    Ok(data.get(offset..end).ok_or("the data ends early")?)
}

pub fn u16_le(data: &[u8], offset: usize) -> Result<u16, BoxError> {
    array(data, offset).map(u16::from_le_bytes)
}

pub fn i16_le(data: &[u8], offset: usize) -> Result<i16, BoxError> {
    array(data, offset).map(i16::from_le_bytes)
}

pub fn u32_le(data: &[u8], offset: usize) -> Result<u32, BoxError> {
    array(data, offset).map(u32::from_le_bytes)
}

pub fn i32_le(data: &[u8], offset: usize) -> Result<i32, BoxError> {
    array(data, offset).map(i32::from_le_bytes)
}

pub fn f32_le(data: &[u8], offset: usize) -> Result<f32, BoxError> {
    array(data, offset).map(f32::from_le_bytes)
}

pub fn f64_le(data: &[u8], offset: usize) -> Result<f64, BoxError> {
    array(data, offset).map(f64::from_le_bytes)
}

pub fn usize_le(data: &[u8], offset: usize) -> Result<usize, BoxError> {
    Ok(usize::try_from(u32_le(data, offset)?)?)
}
