use std::iter::from_fn;

const VARINT: u64 = 0;
const FIXED64: u64 = 1;
const LENGTH: u64 = 2;
const FIXED32: u64 = 5;
const MAX_VARINT_BYTES: usize = 10;
const REFERENCE_IDENTIFIER: u32 = 1;

#[derive(Clone, Copy)]
enum Value<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Fixed,
}

#[derive(Clone, Copy, Default)]
pub struct Message<'a> {
    bytes: &'a [u8],
}

pub fn varint(bytes: &[u8], start: usize) -> Option<(u64, usize)> {
    let mut value = 0_u64;
    for (index, byte) in bytes
        .get(start..)?
        .iter()
        .take(MAX_VARINT_BYTES)
        .enumerate()
    {
        value |= u64::from(byte & 0x7f).checked_shl(u32::try_from(7 * index).ok()?)?;
        if byte & 0x80 == 0 {
            return Some((value, start + index + 1));
        }
    }
    None
}

impl<'a> Message<'a> {
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    fn fields(self) -> impl Iterator<Item = (u32, Value<'a>)> {
        let mut position = 0;
        from_fn(move || {
            let (key, start) = varint(self.bytes, position)?;
            let (value, next) = match key & 7 {
                VARINT => {
                    varint(self.bytes, start).map(|(value, next)| (Value::Varint(value), next))?
                }
                FIXED64 => (Value::Fixed, start + 8),
                FIXED32 => (Value::Fixed, start + 4),
                LENGTH => {
                    let (length, data) = varint(self.bytes, start)?;
                    let end = data.checked_add(usize::try_from(length).ok()?)?;
                    (Value::Bytes(self.bytes.get(data..end)?), end)
                }
                _ => return None,
            };
            (next <= self.bytes.len()).then_some(())?;
            position = next;
            Some((u32::try_from(key >> 3).ok()?, value))
        })
    }

    fn values(self, number: u32) -> impl Iterator<Item = Value<'a>> {
        self.fields()
            .filter_map(move |(field, value)| (field == number).then_some(value))
    }

    #[must_use]
    pub fn varint(self, number: u32) -> Option<u64> {
        self.varints(number).next()
    }

    pub fn varints(self, number: u32) -> impl Iterator<Item = u64> {
        self.values(number).flat_map(|value| {
            let packed = match value {
                Value::Bytes(bytes) => bytes,
                _ => &[],
            };
            let single = match value {
                Value::Varint(single) => Some(single),
                _ => None,
            };
            single.into_iter().chain(packed_varints(packed))
        })
    }

    pub fn all_bytes(self, number: u32) -> impl Iterator<Item = &'a [u8]> {
        self.values(number).filter_map(|value| match value {
            Value::Bytes(bytes) => Some(bytes),
            Value::Varint(_) | Value::Fixed => None,
        })
    }

    #[must_use]
    pub fn bytes(self, number: u32) -> Option<&'a [u8]> {
        self.all_bytes(number).next()
    }

    #[must_use]
    pub fn string(self, number: u32) -> Option<&'a str> {
        self.bytes(number)
            .and_then(|bytes| str::from_utf8(bytes).ok())
    }

    pub fn strings(self, number: u32) -> impl Iterator<Item = &'a str> {
        self.all_bytes(number)
            .filter_map(|bytes| str::from_utf8(bytes).ok())
    }

    #[must_use]
    pub fn message(self, number: u32) -> Option<Self> {
        self.bytes(number).map(Self::new)
    }

    pub fn messages(self, number: u32) -> impl Iterator<Item = Self> {
        self.all_bytes(number).map(Self::new)
    }

    #[must_use]
    pub fn reference(self, number: u32) -> Option<u64> {
        self.message(number)?.varint(REFERENCE_IDENTIFIER)
    }

    pub fn references(self, number: u32) -> impl Iterator<Item = u64> {
        self.messages(number)
            .filter_map(|message| message.varint(REFERENCE_IDENTIFIER))
    }
}

fn packed_varints(bytes: &[u8]) -> impl Iterator<Item = u64> {
    let mut position = 0;
    from_fn(move || {
        let (value, next) = varint(bytes, position)?;
        position = next;
        Some(value)
    })
}
