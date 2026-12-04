use crunch_core::BoxError;

const WORD_BITS: u32 = 16;

pub struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    held: u32,
    count: u32,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            at: 0,
            held: 0,
            count: 0,
        }
    }

    pub fn read(&mut self, width: u32) -> Result<u16, BoxError> {
        if width > WORD_BITS {
            return Err("a bit field is wider than 16 bits".into());
        }
        if self.count < width {
            self.refill()?;
        }
        self.count -= width;
        let value = self.held >> self.count;
        self.held &= mask(self.count);
        Ok(u16::try_from(value)?)
    }

    pub fn flag(&mut self) -> Result<bool, BoxError> {
        Ok(self.read(1)? != 0)
    }

    pub fn zeros(&mut self) -> Result<u32, BoxError> {
        let mut zeros = 0_u32;
        while self.held == 0 {
            zeros = zeros.saturating_add(self.count);
            self.count = 0;
            self.refill()?;
        }
        let top = u32::BITS - 1 - self.held.leading_zeros();
        zeros = zeros.saturating_add(self.count - 1 - top);
        self.count = top;
        self.held &= mask(top);
        Ok(zeros)
    }

    pub fn diff(&mut self, previous: i16) -> Result<i16, BoxError> {
        let magnitude = i16::try_from(self.zeros()?)?;
        let negative = magnitude != 0 && self.flag()?;
        Ok(previous.wrapping_add(if negative { -magnitude } else { magnitude }))
    }

    pub fn bytes(&mut self, length: usize) -> Result<Vec<u8>, BoxError> {
        (0..length)
            .map(|_| Ok(u8::try_from(self.read(8)?)?))
            .collect()
    }

    pub fn u32_le(&mut self) -> Result<u32, BoxError> {
        let bytes: [u8; 4] = self
            .bytes(4)?
            .try_into()
            .map_err(|_| "a length field is truncated")?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn refill(&mut self) -> Result<(), BoxError> {
        let low = *self
            .data
            .get(self.at)
            .ok_or("the compressed stream ends early")?;
        let high = self.data.get(self.at + 1).copied().unwrap_or(0);
        self.at += 2;
        self.held = self.held << WORD_BITS | u32::from(u16::from_le_bytes([low, high]));
        self.count += WORD_BITS;
        Ok(())
    }
}

fn mask(width: u32) -> u32 {
    (1_u32 << width) - 1
}
