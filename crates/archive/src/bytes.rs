use crunch_core::BoxError;

pub const TRUNCATED: &str = "the file is truncated";

pub struct Bytes<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Bytes<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self::at(data, 0)
    }

    pub fn at(data: &'a [u8], position: usize) -> Self {
        Self { data, position }
    }

    pub fn position(&self) -> usize {
        self.position
    }

    pub fn is_empty(&self) -> bool {
        self.position >= self.data.len()
    }

    pub fn rest(&self) -> &'a [u8] {
        self.data.get(self.position..).unwrap_or_default()
    }

    pub fn since(&self, start: usize) -> &'a [u8] {
        self.data.get(start..self.position).unwrap_or_default()
    }

    pub fn take(&mut self, len: usize) -> Result<&'a [u8], BoxError> {
        let taken = slice(self.data, self.position, len)?;
        self.position += len;
        Ok(taken)
    }

    pub fn skip(&mut self, len: usize) -> Result<(), BoxError> {
        self.take(len).map(drop)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], BoxError> {
        Ok(self.take(N)?.try_into()?)
    }

    pub fn u8(&mut self) -> Result<u8, BoxError> {
        Ok(u8::from_be_bytes(self.array()?))
    }

    pub fn be16(&mut self) -> Result<u16, BoxError> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    pub fn be32(&mut self) -> Result<u32, BoxError> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    pub fn be64(&mut self) -> Result<u64, BoxError> {
        Ok(u64::from_be_bytes(self.array()?))
    }

    pub fn le16(&mut self) -> Result<u16, BoxError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn le32(&mut self) -> Result<u32, BoxError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn le_sized(&mut self, width: usize) -> Result<u64, BoxError> {
        let field = self.take(width)?;
        let mut padded = [0; 8];
        padded
            .get_mut(..width)
            .ok_or("a size field is wider than 64 bits")?
            .copy_from_slice(field);
        Ok(u64::from_le_bytes(padded))
    }
}

pub fn slice(data: &[u8], offset: usize, len: usize) -> Result<&[u8], BoxError> {
    offset
        .checked_add(len)
        .and_then(|end| data.get(offset..end))
        .ok_or_else(|| TRUNCATED.into())
}

pub fn index(value: u64) -> Result<usize, BoxError> {
    Ok(usize::try_from(value)?)
}

pub fn copy_back(output: &mut Vec<u8>, distance: usize, length: usize) -> Result<(), BoxError> {
    let start = output
        .len()
        .checked_sub(distance)
        .filter(|_| distance > 0)
        .ok_or("a back reference points outside the data")?;
    for position in start..start.saturating_add(length) {
        let byte = *output.get(position).ok_or(TRUNCATED)?;
        output.push(byte);
    }
    Ok(())
}
