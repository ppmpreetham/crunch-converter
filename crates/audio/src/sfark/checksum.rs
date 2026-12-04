const ADLER_MODULUS: u32 = 65_521;

pub fn adler32(start: u32, data: &[u8]) -> u32 {
    if data.is_empty() {
        return start;
    }
    let (low, high) = data
        .iter()
        .fold((start & 0xFFFF, start >> 16), |(low, high), byte| {
            let low = (low + u32::from(*byte)) % ADLER_MODULUS;
            (low, (high + low) % ADLER_MODULUS)
        });
    high << 16 | low
}

#[derive(Default)]
pub struct FileCheck(u32);

impl FileCheck {
    pub fn bytes(&mut self, data: &[u8]) {
        self.0 = adler32(self.0, data);
    }

    pub fn words(&mut self, words: &[i16]) {
        let sum = words.iter().fold(0_u32, |sum, word| {
            sum.wrapping_add(u32::from((word ^ (word >> 15)).cast_unsigned()))
        });
        self.0 = (self.0 << 1).wrapping_add(sum);
    }

    pub fn value(&self) -> u32 {
        self.0
    }
}
