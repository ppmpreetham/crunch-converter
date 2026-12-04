use crunch_core::BoxError;

use super::encoding::Encoding;

const LONG_RECORD: usize = 0x00ff_ffff;
const MULTI_TABLE: u16 = 0x4200;
const END_MAGIC: &[u8] = b"DrXX";

pub struct Multi {
    pub data_end: usize,
    pub sizes: Vec<usize>,
    pub after: usize,
}

pub struct Zone<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Zone<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }

    pub fn position(&self) -> usize {
        self.position
    }

    pub fn seek(&mut self, position: usize) -> Result<(), BoxError> {
        if position > self.data.len() {
            return Err("a StarOffice record ends outside its stream".into());
        }
        self.position = position;
        Ok(())
    }

    pub fn skip(&mut self, count: usize) -> Result<(), BoxError> {
        self.seek(self.position + count)
    }

    pub fn before(&self, end: usize, width: usize) -> bool {
        self.position + width <= end.min(self.data.len())
    }

    pub fn peek(&self) -> Option<u8> {
        self.data.get(self.position).copied()
    }

    pub fn magic(&self) -> Option<&'a [u8]> {
        self.data.get(self.position..self.position + 4)
    }

    pub fn bytes(&mut self, count: usize) -> Result<&'a [u8], BoxError> {
        let bytes = self
            .data
            .get(self.position..self.position + count)
            .ok_or("a StarOffice record is truncated")?;
        self.position += count;
        Ok(bytes)
    }

    pub fn u8(&mut self) -> Result<u8, BoxError> {
        Ok(u8::from_le_bytes(self.bytes(1)?.try_into()?))
    }

    pub fn u16(&mut self) -> Result<u16, BoxError> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into()?))
    }

    pub fn u32(&mut self) -> Result<usize, BoxError> {
        Ok(usize::try_from(u32::from_le_bytes(
            self.bytes(4)?.try_into()?,
        ))?)
    }

    pub fn f64(&mut self) -> Result<f64, BoxError> {
        Ok(f64::from_le_bytes(self.bytes(8)?.try_into()?))
    }

    pub fn raw_string(&mut self) -> Result<&'a [u8], BoxError> {
        let length = usize::from(self.u16()?);
        self.bytes(length)
    }

    pub fn string(&mut self, encoding: Encoding) -> Result<String, BoxError> {
        Ok(encoding.decode(self.raw_string()?))
    }

    fn end(&self, start: usize, size: usize) -> Result<usize, BoxError> {
        let end = start + size;
        if end < self.position || end > self.data.len() {
            return Err("a StarOffice record has an invalid size".into());
        }
        Ok(end)
    }

    pub fn writer_record(&mut self) -> Result<(u8, usize), BoxError> {
        let start = self.position;
        let header = self.u32()?;
        let size = header >> 8;
        if size == LONG_RECORD {
            return Err("StarWriter records larger than 16 MiB are not supported".into());
        }
        Ok((u8::try_from(header & 0xff)?, self.end(start, size)?))
    }

    pub fn flag_zone(&mut self) -> Result<(u8, usize), BoxError> {
        let flags = self.u8()?;
        Ok((flags, self.position + usize::from(flags & 0x0f)))
    }

    pub fn calc_record(&mut self) -> Result<usize, BoxError> {
        let size = self.u32()?;
        self.end(self.position, size)
    }

    pub fn compat_record(&mut self) -> Result<usize, BoxError> {
        let start = self.position;
        let size = self.u32()?;
        self.end(start, size)
    }

    pub fn drawing_header(&mut self) -> Result<(&'a [u8], u16, usize), BoxError> {
        let start = self.position;
        let magic = self.bytes(4)?;
        if magic == END_MAGIC {
            return Ok((magic, 0, self.position));
        }
        let version = self.u16()?;
        let size = self.u32()?;
        Ok((magic, version, self.end(start, size)?))
    }

    pub fn multi_record(&mut self) -> Result<Multi, BoxError> {
        let data_end = self.calc_record()?;
        let start = self.position;
        self.seek(data_end)?;
        if self.u16()? != MULTI_TABLE {
            return Err("a StarCalc multi record has no size table".into());
        }
        let length = self.u32()?;
        let sizes = (0..length / 4)
            .map(|_| self.u32())
            .collect::<Result<Vec<_>, BoxError>>()?;
        let after = self.position;
        self.seek(start)?;
        Ok(Multi {
            data_end,
            sizes,
            after,
        })
    }
}
