use crunch_core::BoxError;

const TRUNCATED: &str = "the ebook is truncated";

pub fn slice(bytes: &[u8], offset: usize, length: usize) -> Result<&[u8], BoxError> {
    offset
        .checked_add(length)
        .and_then(|end| bytes.get(offset..end))
        .ok_or_else(|| TRUNCATED.into())
}

pub fn within(bytes: &[u8], offset: usize) -> Result<usize, BoxError> {
    if offset <= bytes.len() {
        Ok(offset)
    } else {
        Err(TRUNCATED.into())
    }
}

pub fn tail(bytes: &[u8], offset: usize) -> Result<&[u8], BoxError> {
    bytes.get(offset..).ok_or_else(|| TRUNCATED.into())
}

pub fn byte(bytes: &[u8], offset: usize) -> Result<u8, BoxError> {
    bytes.get(offset).copied().ok_or_else(|| TRUNCATED.into())
}

pub fn be16(bytes: &[u8], offset: usize) -> Result<usize, BoxError> {
    Ok(usize::from(u16::from_be_bytes(array(bytes, offset)?)))
}

pub fn be32(bytes: &[u8], offset: usize) -> Result<usize, BoxError> {
    Ok(usize::try_from(u32::from_be_bytes(array(bytes, offset)?))?)
}

pub fn le16(bytes: &[u8], offset: usize) -> Result<usize, BoxError> {
    Ok(usize::from(u16::from_le_bytes(array(bytes, offset)?)))
}

pub fn le32(bytes: &[u8], offset: usize) -> Result<usize, BoxError> {
    Ok(usize::try_from(u32::from_le_bytes(array(bytes, offset)?))?)
}

pub fn le64(bytes: &[u8], offset: usize) -> Result<usize, BoxError> {
    Ok(usize::try_from(u64::from_le_bytes(array(bytes, offset)?))?)
}

fn array<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N], BoxError> {
    Ok(slice(bytes, offset, N)?.try_into()?)
}
