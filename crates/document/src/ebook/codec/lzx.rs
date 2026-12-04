use crunch_core::BoxError;

use crate::config::MAX_EBOOK_BYTES;
use crate::ebook::binary::le32;

const FRAME_SIZE: usize = 32_768;
const MIN_MATCH: usize = 2;
const NUM_CHARS: usize = 256;
const PRIMARY_LENGTHS: usize = 7;
const SECONDARY_LENGTHS: usize = 249;
const PRETREE_SYMBOLS: usize = 20;
const ALIGNED_SYMBOLS: usize = 8;
const MAIN_SYMBOLS: usize = NUM_CHARS + 290 * 8;
const LENGTH_SYMBOLS: usize = SECONDARY_LENGTHS + 1;
const LENGTH_SAFETY: usize = 64;
const POSITION_SLOTS: [usize; 7] = [30, 32, 34, 36, 38, 42, 50];
const MAX_SLOTS: usize = 290;
const MIN_WINDOW_BITS: usize = 15;
const MAX_CODE_BITS: usize = 16;
const MAX_PADDING: usize = 4;
const E8_FRAMES: usize = 32_768;
const E8_TAIL: usize = 10;
const E8: u8 = 0xe8;
const CORRUPT: &str = "the LZX stream is corrupt";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Block {
    Invalid,
    Verbatim,
    Aligned,
    Uncompressed,
}

struct Bits<'a> {
    input: &'a [u8],
    position: usize,
    buffer: u64,
    count: usize,
    padding: usize,
}

struct Huffman {
    counts: [u16; MAX_CODE_BITS + 1],
    symbols: Vec<u16>,
}

struct Decoder<'a> {
    bits: Bits<'a>,
    window: Vec<u8>,
    position: usize,
    frame_start: usize,
    repeats: [usize; 3],
    bases: Vec<usize>,
    main_lengths: Vec<u8>,
    length_lengths: Vec<u8>,
    main: Option<Huffman>,
    lengths: Option<Huffman>,
    aligned: Option<Huffman>,
    block: Block,
    block_length: usize,
    remaining: usize,
    offsets: usize,
    intel_size: i32,
    intel_started: bool,
    header_read: bool,
    output: Vec<u8>,
}

pub fn decompress(
    input: &[u8],
    window_bits: usize,
    reset_frames: Option<usize>,
    length: usize,
) -> Result<Vec<u8>, BoxError> {
    if length > MAX_EBOOK_BYTES {
        return Err("the LZX stream is too large".into());
    }
    Decoder::new(input, window_bits, length)?.run(reset_frames, length)
}

fn extra_bits(slot: usize) -> usize {
    match slot {
        0..4 => 0,
        4..36 => slot / 2 - 1,
        _ => 17,
    }
}

impl<'a> Decoder<'a> {
    fn new(input: &'a [u8], window_bits: usize, length: usize) -> Result<Self, BoxError> {
        let slots = window_bits
            .checked_sub(MIN_WINDOW_BITS)
            .and_then(|index| POSITION_SLOTS.get(index))
            .ok_or("unsupported LZX window size")?;
        let bases = (0..MAX_SLOTS)
            .scan(0, |base, slot| {
                let current = *base;
                *base += 1 << extra_bits(slot);
                Some(current)
            })
            .collect();
        let mut decoder = Self {
            bits: Bits {
                input,
                position: 0,
                buffer: 0,
                count: 0,
                padding: 0,
            },
            window: vec![0; 1 << window_bits],
            position: 0,
            frame_start: 0,
            repeats: [1; 3],
            bases,
            main_lengths: vec![0; MAIN_SYMBOLS + LENGTH_SAFETY],
            length_lengths: vec![0; LENGTH_SYMBOLS + LENGTH_SAFETY],
            main: None,
            lengths: None,
            aligned: None,
            block: Block::Invalid,
            block_length: 0,
            remaining: 0,
            offsets: slots << 3,
            intel_size: 0,
            intel_started: false,
            header_read: false,
            output: Vec::with_capacity(length),
        };
        decoder.reset();
        Ok(decoder)
    }

    fn run(mut self, reset_frames: Option<usize>, length: usize) -> Result<Vec<u8>, BoxError> {
        let mut frame = 0;
        while self.output.len() < length {
            if reset_frames.is_some_and(|interval| interval > 0 && frame % interval == 0) {
                self.reset();
            }
            self.frame(frame, (length - self.output.len()).min(FRAME_SIZE))?;
            frame += 1;
        }
        Ok(self.output)
    }

    fn reset(&mut self) {
        self.repeats = [1; 3];
        self.header_read = false;
        self.remaining = 0;
        self.block = Block::Invalid;
        self.main_lengths
            .iter_mut()
            .take(MAIN_SYMBOLS)
            .for_each(|length| *length = 0);
        self.length_lengths
            .iter_mut()
            .take(LENGTH_SYMBOLS)
            .for_each(|length| *length = 0);
    }

    fn frame(&mut self, frame: usize, frame_size: usize) -> Result<(), BoxError> {
        if !self.header_read {
            let mut size = 0;
            if self.bits.read(1)? == 1 {
                size = (self.bits.read(16)? << 16) | self.bits.read(16)?;
            }
            self.intel_size = i32::from_ne_bytes(u32::try_from(size)?.to_ne_bytes());
            self.header_read = true;
        }
        let mut todo = self.frame_start + frame_size - self.position;
        while todo > 0 {
            if self.remaining == 0 {
                self.start_block()?;
            }
            let run = self.remaining.min(todo);
            todo -= run;
            self.remaining -= run;
            match self.block {
                Block::Verbatim | Block::Aligned => self.decode_run(run)?,
                Block::Uncompressed => self.copy_run(run)?,
                Block::Invalid => return Err(CORRUPT.into()),
            }
        }
        if self.position - self.frame_start != frame_size {
            return Err(CORRUPT.into());
        }
        self.bits.realign()?;
        self.emit(frame, frame_size)?;
        self.frame_start += frame_size;
        if self.position == self.window.len() {
            self.position = 0;
        }
        if self.frame_start == self.window.len() {
            self.frame_start = 0;
        }
        Ok(())
    }

    fn start_block(&mut self) -> Result<(), BoxError> {
        if self.block == Block::Uncompressed && self.block_length & 1 == 1 {
            self.bits.raw(1)?;
        }
        self.block = match self.bits.read(3)? {
            1 => Block::Verbatim,
            2 => Block::Aligned,
            3 => Block::Uncompressed,
            _ => return Err(CORRUPT.into()),
        };
        self.block_length = (self.bits.read(16)? << 8) | self.bits.read(8)?;
        self.remaining = self.block_length;
        match self.block {
            Block::Aligned => {
                let lengths = (0..ALIGNED_SYMBOLS)
                    .map(|_| Ok(u8::try_from(self.bits.read(3)?)?))
                    .collect::<Result<Vec<u8>, BoxError>>()?;
                self.aligned = Huffman::build(&lengths)?;
                self.read_trees()
            }
            Block::Verbatim => self.read_trees(),
            Block::Uncompressed => self.start_uncompressed(),
            Block::Invalid => Err(CORRUPT.into()),
        }
    }

    fn read_trees(&mut self) -> Result<(), BoxError> {
        read_lengths(&mut self.bits, &mut self.main_lengths, 0, NUM_CHARS)?;
        read_lengths(
            &mut self.bits,
            &mut self.main_lengths,
            NUM_CHARS,
            NUM_CHARS + self.offsets,
        )?;
        self.main = Some(
            Huffman::build(self.main_lengths.get(..MAIN_SYMBOLS).ok_or(CORRUPT)?)?
                .ok_or(CORRUPT)?,
        );
        if self
            .main_lengths
            .get(usize::from(E8))
            .is_some_and(|&length| length != 0)
        {
            self.intel_started = true;
        }
        read_lengths(
            &mut self.bits,
            &mut self.length_lengths,
            0,
            SECONDARY_LENGTHS,
        )?;
        self.lengths = Huffman::build(self.length_lengths.get(..LENGTH_SYMBOLS).ok_or(CORRUPT)?)?;
        Ok(())
    }

    fn start_uncompressed(&mut self) -> Result<(), BoxError> {
        self.intel_started = true;
        self.bits.align()?;
        let header = self.bits.raw(12)?;
        let window = self.window.len();
        self.repeats = [le32(header, 0)?, le32(header, 4)?, le32(header, 8)?];
        if self.repeats.iter().any(|&offset| offset >= window) {
            return Err(CORRUPT.into());
        }
        Ok(())
    }

    fn copy_run(&mut self, run: usize) -> Result<(), BoxError> {
        let bytes = self.bits.raw(run)?;
        self.window
            .get_mut(self.position..self.position + run)
            .ok_or(CORRUPT)?
            .copy_from_slice(bytes);
        self.position += run;
        Ok(())
    }

    fn decode_run(&mut self, run: usize) -> Result<(), BoxError> {
        let end = self.position + run;
        while self.position < end {
            let element = self.main.as_ref().ok_or(CORRUPT)?.decode(&mut self.bits)?;
            if let Some(literal) = element
                .checked_sub(NUM_CHARS)
                .map_or(Some(element), |_| None)
            {
                *self.window.get_mut(self.position).ok_or(CORRUPT)? = u8::try_from(literal)?;
                self.position += 1;
            } else {
                let (offset, length) = self.read_match(element - NUM_CHARS)?;
                if self.position + length > end {
                    return Err(CORRUPT.into());
                }
                self.copy_match(offset, length)?;
            }
        }
        Ok(())
    }

    fn read_match(&mut self, element: usize) -> Result<(usize, usize), BoxError> {
        let mut length = element & PRIMARY_LENGTHS;
        if length == PRIMARY_LENGTHS {
            length += self
                .lengths
                .as_ref()
                .ok_or(CORRUPT)?
                .decode(&mut self.bits)?;
        }
        length += MIN_MATCH;
        let slot = element >> 3;
        let offset = match slot {
            0 => self.repeats[0],
            1 | 2 => {
                let offset = self.repeats.get(slot).copied().ok_or(CORRUPT)?;
                self.repeats.swap(0, slot);
                offset
            }
            _ => {
                let offset = self.read_offset(slot)?;
                self.repeats = [offset, self.repeats[0], self.repeats[1]];
                offset
            }
        };
        Ok((offset, length))
    }

    fn read_offset(&mut self, slot: usize) -> Result<usize, BoxError> {
        let extra = extra_bits(slot);
        let mut offset = self
            .bases
            .get(slot)
            .ok_or(CORRUPT)?
            .checked_sub(2)
            .ok_or(CORRUPT)?;
        if extra >= 3 && self.block == Block::Aligned {
            if extra > 3 {
                offset += self.bits.read(extra - 3)? << 3;
            }
            offset += self
                .aligned
                .as_ref()
                .ok_or(CORRUPT)?
                .decode(&mut self.bits)?;
        } else if extra > 0 {
            offset += self.bits.read(extra)?;
        }
        Ok(offset)
    }

    fn copy_match(&mut self, offset: usize, length: usize) -> Result<(), BoxError> {
        let size = self.window.len();
        if self.position + length > size || offset == 0 {
            return Err(CORRUPT.into());
        }
        let source = match self.position.checked_sub(offset) {
            Some(source) => source,
            None if offset <= self.output.len() && offset - self.position <= size => {
                size - (offset - self.position)
            }
            None => return Err(CORRUPT.into()),
        };
        (0..length).try_for_each(|index| {
            let byte = *self.window.get((source + index) % size).ok_or(CORRUPT)?;
            *self.window.get_mut(self.position + index).ok_or(CORRUPT)? = byte;
            Ok::<_, BoxError>(())
        })?;
        self.position += length;
        Ok(())
    }

    fn emit(&mut self, frame: usize, frame_size: usize) -> Result<(), BoxError> {
        let data = self
            .window
            .get(self.frame_start..self.frame_start + frame_size)
            .ok_or(CORRUPT)?;
        let start = self.output.len();
        self.output.extend_from_slice(data);
        if self.intel_started && self.intel_size != 0 && frame < E8_FRAMES && frame_size > E8_TAIL {
            translate_calls(
                self.output.get_mut(start..).ok_or(CORRUPT)?,
                i32::try_from(start)?,
                self.intel_size,
            );
        }
        Ok(())
    }
}

fn translate_calls(data: &mut [u8], start: i32, file_size: i32) {
    let end = data.len() - E8_TAIL;
    let mut index = 0;
    let mut position = start;
    while index < end {
        let is_call = data.get(index) == Some(&E8);
        index += 1;
        if !is_call {
            position = position.wrapping_add(1);
            continue;
        }
        if let Some(bytes) = data.get_mut(index..index + 4)
            && let Ok(word) = <[u8; 4]>::try_from(&*bytes)
        {
            let absolute = i32::from_le_bytes(word);
            if absolute >= position.wrapping_neg() && absolute < file_size {
                let relative = if absolute >= 0 {
                    absolute.wrapping_sub(position)
                } else {
                    absolute.wrapping_add(file_size)
                };
                bytes.copy_from_slice(&relative.to_le_bytes());
            }
        }
        index += 4;
        position = position.wrapping_add(5);
    }
}

fn read_lengths(
    bits: &mut Bits<'_>,
    lengths: &mut [u8],
    first: usize,
    last: usize,
) -> Result<(), BoxError> {
    let pretree_lengths = (0..PRETREE_SYMBOLS)
        .map(|_| Ok(u8::try_from(bits.read(4)?)?))
        .collect::<Result<Vec<u8>, BoxError>>()?;
    let pretree = Huffman::build(&pretree_lengths)?.ok_or(CORRUPT)?;
    let mut index = first;
    while index < last {
        let (run, symbol) = match pretree.decode(bits)? {
            17 => (bits.read(4)? + 4, None),
            18 => (bits.read(5)? + 20, None),
            19 => (bits.read(1)? + 4, Some(pretree.decode(bits)?)),
            symbol => (1, Some(symbol)),
        };
        let value = symbol.map(|delta| {
            let current = lengths.get(index).copied().map_or(0, usize::from);
            u8::try_from((current + 17 - delta) % 17).unwrap_or(0)
        });
        (index..index + run).for_each(|position| {
            if let Some(length) = lengths.get_mut(position) {
                *length = value.unwrap_or(0);
            }
        });
        index += run;
    }
    Ok(())
}

impl Huffman {
    fn build(lengths: &[u8]) -> Result<Option<Self>, BoxError> {
        let mut counts = [0_u16; MAX_CODE_BITS + 1];
        lengths.iter().try_for_each(|&length| {
            *counts.get_mut(usize::from(length)).ok_or(CORRUPT)? += 1;
            Ok::<_, BoxError>(())
        })?;
        counts[0] = 0;
        if counts.iter().all(|&count| count == 0) {
            return Ok(None);
        }
        let left = counts.iter().skip(1).try_fold(1_i64, |left, &count| {
            let left = left * 2 - i64::from(count);
            (left >= 0).then_some(left)
        });
        if left != Some(0) {
            return Err(CORRUPT.into());
        }
        let mut symbols: Vec<u16> = (0..lengths.len())
            .filter(|&symbol| lengths.get(symbol).is_some_and(|&length| length > 0))
            .map(u16::try_from)
            .collect::<Result<_, _>>()?;
        symbols.sort_by_key(|&symbol| lengths.get(usize::from(symbol)).copied().unwrap_or(0));
        Ok(Some(Self { counts, symbols }))
    }

    fn decode(&self, bits: &mut Bits<'_>) -> Result<usize, BoxError> {
        bits.ensure(MAX_CODE_BITS)?;
        let peeked = bits.peek(MAX_CODE_BITS);
        let (mut code, mut first, mut index) = (0, 0, 0);
        for length in 1..=MAX_CODE_BITS {
            code |= (peeked >> (MAX_CODE_BITS - length)) & 1;
            let count = self.counts.get(length).copied().map_or(0, usize::from);
            if code < first + count {
                bits.remove(length);
                return Ok(usize::from(
                    *self.symbols.get(index + code - first).ok_or(CORRUPT)?,
                ));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(CORRUPT.into())
    }
}

impl<'a> Bits<'a> {
    fn ensure(&mut self, count: usize) -> Result<(), BoxError> {
        while self.count < count {
            let word = u16::from_le_bytes([self.next_byte()?, self.next_byte()?]);
            self.buffer |= u64::from(word) << (48 - self.count);
            self.count += 16;
        }
        Ok(())
    }

    fn next_byte(&mut self) -> Result<u8, BoxError> {
        if let Some(&byte) = self.input.get(self.position) {
            self.position += 1;
            return Ok(byte);
        }
        self.padding += 1;
        if self.padding > MAX_PADDING {
            return Err("the LZX stream ended early".into());
        }
        Ok(0)
    }

    fn peek(&self, count: usize) -> usize {
        if count == 0 {
            return 0;
        }
        usize::try_from(self.buffer >> (64 - count)).unwrap_or(0)
    }

    fn remove(&mut self, count: usize) {
        self.buffer <<= count;
        self.count -= count;
    }

    fn read(&mut self, count: usize) -> Result<usize, BoxError> {
        self.ensure(count)?;
        let value = self.peek(count);
        self.remove(count);
        Ok(value)
    }

    fn realign(&mut self) -> Result<(), BoxError> {
        if self.count > 0 {
            self.ensure(16)?;
        }
        let excess = self.count & 15;
        if excess > 0 {
            self.remove(excess);
        }
        Ok(())
    }

    fn align(&mut self) -> Result<(), BoxError> {
        if self.count == 0 {
            self.ensure(16)?;
        }
        self.count = 0;
        self.buffer = 0;
        Ok(())
    }

    fn raw(&mut self, length: usize) -> Result<&'a [u8], BoxError> {
        let bytes = self
            .input
            .get(self.position..self.position + length)
            .ok_or("the LZX stream ended early")?;
        self.position += length;
        Ok(bytes)
    }
}
