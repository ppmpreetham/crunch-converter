use crunch_core::BoxError;

use crate::ebook::binary::{be16, be32, slice};

const KIND_OFFSET: usize = 60;
const KIND_LENGTH: usize = 8;
const COUNT_OFFSET: usize = 76;
const RECORDS_OFFSET: usize = 78;
const RECORD_ENTRY: usize = 8;

pub struct Database<'a> {
    input: &'a [u8],
    offsets: Vec<usize>,
}

impl<'a> Database<'a> {
    pub fn open(input: &'a [u8]) -> Result<Self, BoxError> {
        let count = be16(input, COUNT_OFFSET)?;
        let offsets = (0..count)
            .map(|index| be32(input, RECORDS_OFFSET + index * RECORD_ENTRY))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { input, offsets })
    }

    pub fn kind(&self) -> Result<&'a [u8], BoxError> {
        slice(self.input, KIND_OFFSET, KIND_LENGTH)
    }

    pub fn count(&self) -> usize {
        self.offsets.len()
    }

    pub fn record(&self, index: usize) -> Result<&'a [u8], BoxError> {
        let start = *self
            .offsets
            .get(index)
            .ok_or("the Palm database record does not exist")?;
        let end = self
            .offsets
            .get(index + 1)
            .copied()
            .unwrap_or(self.input.len());
        self.input
            .get(start..end.max(start))
            .ok_or_else(|| "the Palm database record is out of bounds".into())
    }
}
