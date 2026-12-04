pub const BITS_PER_SAMPLE: u16 = 16;
pub const STREAMINFO_MIN_BLOCK: usize = 8;
pub const STREAMINFO_MAX_BLOCK: usize = 10;
pub const MAX_OUTPUT_SAMPLES: usize = 1 << 27;
#[cfg(feature = "gpl")]
pub const MAX_SFARK_OUTPUT: usize = 1 << 30;
