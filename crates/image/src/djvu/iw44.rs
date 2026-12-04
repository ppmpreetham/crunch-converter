use crunch_core::BoxError;

use super::zp::Zp;
use crate::config::MAX_PIXELS;

const QUANTIZATION: [i32; 16] = [
    0x0000_4000,
    0x0000_8000,
    0x0000_8000,
    0x0001_0000,
    0x0001_0000,
    0x0001_0000,
    0x0002_0000,
    0x0002_0000,
    0x0002_0000,
    0x0004_0000,
    0x0004_0000,
    0x0004_0000,
    0x0008_0000,
    0x0004_0000,
    0x0004_0000,
    0x0008_0000,
];
const BAND_FIRST: [usize; 10] = [0, 1, 2, 3, 4, 8, 12, 16, 32, 48];
const BAND_COUNT: [usize; 10] = [1, 1, 1, 1, 4, 4, 4, 16, 16, 16];
const ZERO: u8 = 1;
const ACTIVE: u8 = 2;
const NEW: u8 = 4;
const UNKNOWN: u8 = 8;
const BLOCK_SIDE: usize = 32;
const BLOCK: usize = BLOCK_SIDE * BLOCK_SIDE;
const BUCKET: usize = 16;
const MAX_EXPECTATION: usize = 7;
const QUANT_LIMIT: i32 = 0x8000;
const OUTPUT_SHIFT: i32 = 6;
const OUTPUT_ROUND: i32 = 1 << (OUTPUT_SHIFT - 1);
const CODEC_MAJOR: u8 = 1;
const CODEC_MINOR: u8 = 2;
const GRAY_FLAG: u8 = 0x80;
const FULL_CHROMA_FLAG: u8 = 0x80;

pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

struct Codec {
    low: [i32; 16],
    high: [i32; 10],
    band: usize,
    finished: bool,
    start: [u8; 32],
    bucket: [[u8; 8]; 10],
    mantissa: u8,
    root: u8,
    coefficient_state: [u8; BLOCK / 4],
    bucket_state: [u8; BUCKET],
}

impl Codec {
    fn new() -> Self {
        let mut low = [0; 16];
        low[..4].copy_from_slice(&QUANTIZATION[..4]);
        low[4..8].fill(QUANTIZATION[4]);
        low[8..12].fill(QUANTIZATION[5]);
        low[12..].fill(QUANTIZATION[6]);
        let mut high = [0; 10];
        high[1..].copy_from_slice(&QUANTIZATION[7..]);
        Self {
            low,
            high,
            band: 0,
            finished: false,
            start: [0; 32],
            bucket: [[0; 8]; 10],
            mantissa: 0,
            root: 0,
            coefficient_state: [0; BLOCK / 4],
            bucket_state: [0; BUCKET],
        }
    }

    fn null_slice(&mut self) -> bool {
        let live = |threshold: i32| threshold > 0 && threshold < QUANT_LIMIT;
        if self.band > 0 {
            return !live(self.high[self.band]);
        }
        let mut null = true;
        for (state, threshold) in self.coefficient_state.iter_mut().zip(self.low) {
            *state = if live(threshold) { UNKNOWN } else { ZERO };
            null &= !live(threshold);
        }
        null
    }

    fn finish(&mut self) -> bool {
        self.high[self.band] >>= 1;
        if self.band == 0 {
            self.low.iter_mut().for_each(|threshold| *threshold >>= 1);
        }
        self.band += 1;
        if self.band >= BAND_FIRST.len() {
            self.band = 0;
            if self.high[BAND_FIRST.len() - 1] == 0 {
                self.finished = true;
                return false;
            }
        }
        true
    }

    fn prepare(&mut self, first: usize, count: usize, block: &[i16]) -> u8 {
        if first == 0 {
            let mut combined = 0;
            for (state, value) in self.coefficient_state.iter_mut().zip(block).take(BUCKET) {
                if *state != ZERO {
                    *state = if *value == 0 { UNKNOWN } else { ACTIVE };
                }
                combined |= *state;
            }
            self.bucket_state[0] = combined;
            return combined;
        }
        let mut combined = 0;
        for bucket in 0..count {
            let values = block.iter().skip((first + bucket) * BUCKET).take(BUCKET);
            let states = self.coefficient_state.iter_mut().skip(bucket * BUCKET);
            let mut merged = 0;
            for (state, value) in states.zip(values) {
                *state = if *value == 0 { UNKNOWN } else { ACTIVE };
                merged |= *state;
            }
            if let Some(slot) = self.bucket_state.get_mut(bucket) {
                *slot = merged;
            }
            combined |= merged;
        }
        combined
    }

    fn decode_block(&mut self, zp: &mut Zp, block: &mut [i16]) {
        let (first, count) = (BAND_FIRST[self.band], BAND_COUNT[self.band]);
        let mut state = self.prepare(first, count, block);
        if count < BUCKET
            || state & ACTIVE != 0
            || (state & UNKNOWN != 0 && zp.decode(&mut self.root))
        {
            state |= NEW;
        }
        if state & NEW != 0 {
            self.mark_buckets(zp, block, first, count, state);
            self.activate(zp, block, first, count);
        }
        if state & ACTIVE != 0 {
            self.refine(zp, block, first, count);
        }
    }

    fn mark_buckets(&mut self, zp: &mut Zp, block: &[i16], first: usize, count: usize, state: u8) {
        for bucket in 0..count {
            if self.bucket_state[bucket] & UNKNOWN == 0 {
                continue;
            }
            let mut context = 0;
            if self.band > 0 {
                let parent = (first + bucket) << 2;
                let lit = block
                    .iter()
                    .skip(parent)
                    .take(4)
                    .map(|value| usize::from(*value != 0));
                context = lit.enumerate().fold(0, |sum, (index, lit)| {
                    if index == 3 && sum >= 3 {
                        sum
                    } else {
                        sum + lit
                    }
                });
            }
            if state & ACTIVE != 0 {
                context |= 4;
            }
            if zp.decode(&mut self.bucket[self.band][context]) {
                self.bucket_state[bucket] |= NEW;
            }
        }
    }

    fn activate(&mut self, zp: &mut Zp, block: &mut [i16], first: usize, count: usize) {
        let mut threshold = self.high[self.band];
        for bucket in 0..count {
            let bucket_state = self.bucket_state[bucket];
            if bucket_state & NEW == 0 {
                continue;
            }
            let offset = bucket * BUCKET;
            let states = &mut self.coefficient_state[offset..offset + BUCKET];
            let mut expectation = states.iter().filter(|state| **state & UNKNOWN != 0).count();
            for (index, state) in states.iter_mut().enumerate() {
                if *state & UNKNOWN == 0 {
                    continue;
                }
                if self.band == 0 {
                    threshold = self.low[index];
                }
                let mut context = expectation.min(MAX_EXPECTATION);
                if bucket_state & ACTIVE != 0 {
                    context |= 8;
                }
                if zp.decode(&mut self.start[context]) {
                    *state |= NEW;
                    let half = threshold >> 1;
                    let value = threshold + half - (half >> 2);
                    let value = if zp.decode_wavelet() { -value } else { value };
                    if let Some(slot) = block.get_mut((first + bucket) * BUCKET + index) {
                        *slot = narrow(value);
                    }
                    expectation = 0;
                } else {
                    expectation = expectation.saturating_sub(1);
                }
            }
        }
    }

    fn refine(&mut self, zp: &mut Zp, block: &mut [i16], first: usize, count: usize) {
        let mut threshold = self.high[self.band];
        for bucket in 0..count {
            if self.bucket_state[bucket] & ACTIVE == 0 {
                continue;
            }
            let offset = bucket * BUCKET;
            let states = &self.coefficient_state[offset..offset + BUCKET];
            let values = block.iter_mut().skip((first + bucket) * BUCKET);
            for (index, (state, slot)) in states.iter().zip(values).enumerate() {
                if state & ACTIVE == 0 {
                    continue;
                }
                if self.band == 0 {
                    threshold = self.low[index];
                }
                let mut magnitude = i32::from(*slot).abs();
                let up = if magnitude <= 3 * threshold {
                    magnitude += threshold >> 2;
                    zp.decode(&mut self.mantissa)
                } else {
                    zp.decode_wavelet()
                };
                magnitude += if up {
                    threshold >> 1
                } else {
                    (threshold >> 1) - threshold
                };
                *slot = narrow(if *slot > 0 { magnitude } else { -magnitude });
            }
        }
    }
}

struct Plane {
    width: usize,
    height: usize,
    padded_width: usize,
    padded_height: usize,
    coefficients: Vec<i16>,
    codec: Codec,
}

impl Plane {
    fn new(width: usize, height: usize) -> Self {
        let padded_width = width.div_ceil(BLOCK_SIDE) * BLOCK_SIDE;
        let padded_height = height.div_ceil(BLOCK_SIDE) * BLOCK_SIDE;
        Self {
            width,
            height,
            padded_width,
            padded_height,
            coefficients: vec![0; padded_width * padded_height],
            codec: Codec::new(),
        }
    }

    fn slice(&mut self, zp: &mut Zp) -> bool {
        if self.codec.finished {
            return false;
        }
        if !self.codec.null_slice() {
            for block in self.coefficients.as_chunks_mut::<BLOCK>().0 {
                self.codec.decode_block(zp, block);
            }
        }
        self.codec.finish()
    }

    fn render(&self, half: bool) -> Vec<i8> {
        let stride = self.padded_width;
        let mut data = vec![0i16; stride * self.padded_height];
        let blocks_per_row = stride / BLOCK_SIDE;
        for (block, values) in self.coefficients.as_chunks::<BLOCK>().0.iter().enumerate() {
            let (row, column) = (block / blocks_per_row, block % blocks_per_row);
            for (index, value) in values.iter().enumerate() {
                let position = zigzag(index);
                let y = row * BLOCK_SIDE + position / BLOCK_SIDE;
                let x = column * BLOCK_SIDE + position % BLOCK_SIDE;
                if let Some(slot) = data.get_mut(y * stride + x) {
                    *slot = *value;
                }
            }
        }
        let finest = if half { 2 } else { 1 };
        let mut scale = BLOCK_SIDE / 2;
        while scale >= finest {
            vertical(&mut data, self.width, self.height, stride, scale);
            horizontal(&mut data, self.width, self.height, stride, scale);
            scale >>= 1;
        }
        if half {
            replicate(&mut data, stride);
        }
        data.chunks_exact(stride)
            .take(self.height)
            .flat_map(|row| row.iter().take(self.width))
            .map(|value| {
                let scaled = (i32::from(*value) + OUTPUT_ROUND) >> OUTPUT_SHIFT;
                i8::try_from(scaled.clamp(-128, 127)).unwrap_or_default()
            })
            .collect()
    }
}

fn zigzag(index: usize) -> usize {
    (0..5).fold(0, |position, bit| {
        let column = ((index >> (2 * bit)) & 1) << (4 - bit);
        let row = ((index >> (2 * bit + 1)) & 1) << (4 - bit);
        position | column | (row * BLOCK_SIDE)
    })
}

fn narrow(value: i32) -> i16 {
    i16::try_from(value.clamp(i32::from(i16::MIN), i32::from(i16::MAX))).unwrap_or_default()
}

fn replicate(data: &mut [i16], stride: usize) {
    for pair in data.chunks_exact_mut(stride * 2) {
        let (top, bottom) = pair.split_at_mut(stride);
        for (column, chunk) in top.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            chunk[1] = chunk[0];
            if let Some(below) = bottom.get_mut(column * 2..column * 2 + 2) {
                below.fill(chunk[0]);
            }
        }
    }
}

fn vertical(data: &mut [i16], width: usize, height: usize, stride: usize, scale: usize) {
    let step = scale * stride;
    let rows = (height.saturating_sub(1)) / scale + 1;
    let read = |data: &[i16], row: usize, column: usize| {
        data.get(row * step + column)
            .map_or(0, |value| i32::from(*value))
    };
    let mut y = 0;
    while y < rows + 3 {
        for column in (0..width).step_by(scale) {
            if y < rows {
                let above = if y >= 1 { read(data, y - 1, column) } else { 0 };
                let below = if y + 1 < rows {
                    read(data, y + 1, column)
                } else {
                    0
                };
                let far_above = if y >= 3 { read(data, y - 3, column) } else { 0 };
                let far_below = if y + 3 < rows {
                    read(data, y + 3, column)
                } else {
                    0
                };
                let (a, b) = (above + below, far_above + far_below);
                let value = read(data, y, column) - (((a << 3) + a - b + 16) >> 5);
                if let Some(slot) = data.get_mut(y * step + column) {
                    *slot = narrow(value);
                }
            }
            if y >= 3 {
                let row = y - 3;
                let delta = if y >= 6 && y < rows {
                    let a = read(data, row - 1, column) + read(data, row + 1, column);
                    let b = read(data, row - 3, column) + read(data, row + 3, column);
                    ((a << 3) + a - b + 8) >> 4
                } else {
                    let neighbour = if y - 2 < rows { row + 1 } else { row - 1 };
                    (read(data, row - 1, column) + read(data, neighbour, column) + 1) >> 1
                };
                if let Some(slot) = data.get_mut(row * step + column) {
                    *slot = narrow(i32::from(*slot) + delta);
                }
            }
        }
        y += 2;
    }
}

fn horizontal(data: &mut [i16], width: usize, height: usize, stride: usize, scale: usize) {
    for row in (0..height).step_by(scale) {
        if let Some(line) = data.get_mut(row * stride..row * stride + width) {
            lift_row(line, scale);
        }
    }
}

fn lift_row(line: &mut [i16], s: usize) {
    let width = line.len();
    let read = |line: &[i16], index: usize| line.get(index).map_or(0, |value| i32::from(*value));
    let predict = |a: [i32; 4]| (((a[1] + a[2]) << 3) + (a[1] + a[2]) - a[0] - a[3] + 16) >> 5;
    let update = |b: [i32; 4]| (((b[1] + b[2]) << 3) + (b[1] + b[2]) - b[0] - b[3] + 8) >> 4;
    let (mut a, mut b) = ([0i32; 4], [0i32; 4]);
    let mut q = 0;
    let mut step = 0;
    while q < width {
        let far = match (q + 3 * s < width, step) {
            (true, _) => read(line, q + 3 * s),
            (false, 1 | 2) => a[3],
            (false, _) => 0,
        };
        a = [a[1], a[2], a[3], far];
        if step == 0 {
            a = [0, 0, if q + s < width { read(line, q + s) } else { 0 }, far];
        }
        b = [b[1], b[2], b[3], read(line, q) - predict(a)];
        if let Some(slot) = line.get_mut(q) {
            *slot = narrow(b[3]);
        }
        match step {
            0 => b[2] = b[3],
            1 => {}
            2 => adjust(line, q - 3 * s, (b[1] + b[2] + 1) >> 1),
            _ => adjust(line, q - 3 * s, update(b)),
        }
        step += 1;
        q += 2 * s;
    }
    while q < width + 3 * s {
        b = [b[1], b[2], b[3], b[3]];
        if q >= 3 * s {
            adjust(line, q - 3 * s, (b[1] + b[2] + 1) >> 1);
        }
        q += 2 * s;
    }
}

fn adjust(line: &mut [i16], index: usize, delta: i32) {
    if let Some(slot) = line.get_mut(index) {
        *slot = narrow(i32::from(*slot) + delta);
    }
}

pub fn decode(chunks: &[&[u8]]) -> Result<Picture, BoxError> {
    let mut image: Option<Wavelet> = None;
    for (serial, chunk) in chunks.iter().enumerate() {
        let (&[number, slices], rest) = chunk
            .split_first_chunk::<2>()
            .ok_or("the iw44 chunk is truncated")?;
        if usize::from(number) != serial {
            return Err("the iw44 chunks are out of order".into());
        }
        let data = if image.is_some() {
            rest
        } else {
            let (wavelet, data) = Wavelet::open(rest)?;
            image = Some(wavelet);
            data
        };
        if let Some(wavelet) = image.as_mut() {
            wavelet.decode(data, usize::from(slices))?;
        }
    }
    image
        .map(|wavelet| wavelet.picture())
        .ok_or_else(|| "the iw44 image is empty".into())
}

struct Wavelet {
    luma: Plane,
    chroma: Option<(Plane, Plane)>,
    delay: usize,
    half: bool,
    slice: usize,
}

impl Wavelet {
    fn open(header: &[u8]) -> Result<(Self, &[u8]), BoxError> {
        let (&[major, minor, width_high, width_low, height_high, height_low], rest) = header
            .split_first_chunk::<6>()
            .ok_or("the iw44 header is truncated")?;
        if major & 0x7f != CODEC_MAJOR || minor > CODEC_MINOR {
            return Err("the iw44 codec version is unsupported".into());
        }
        let width = usize::from(u16::from_be_bytes([width_high, width_low]));
        let height = usize::from(u16::from_be_bytes([height_high, height_low]));
        if width == 0 || height == 0 || width * height > MAX_PIXELS {
            return Err("the iw44 image size is out of range".into());
        }
        let (flags, rest) = match (minor >= 2, rest.split_first()) {
            (true, Some((flags, rest))) => (*flags, rest),
            (true, None) => return Err("the iw44 header is truncated".into()),
            (false, _) => (0, rest),
        };
        let chroma = (major & GRAY_FLAG == 0)
            .then(|| (Plane::new(width, height), Plane::new(width, height)));
        let wavelet = Self {
            luma: Plane::new(width, height),
            chroma,
            delay: usize::from(flags & 0x7f),
            half: minor >= 2 && flags & FULL_CHROMA_FLAG == 0,
            slice: 0,
        };
        Ok((wavelet, rest))
    }

    fn decode(&mut self, data: &[u8], slices: usize) -> Result<(), BoxError> {
        let mut zp = Zp::new(data);
        let end = self.slice + slices;
        let mut more = true;
        while more && self.slice < end {
            more = self.luma.slice(&mut zp);
            if let Some((blue, red)) = self.chroma.as_mut()
                && self.delay <= self.slice
            {
                more |= blue.slice(&mut zp);
                more |= red.slice(&mut zp);
            }
            self.slice += 1;
            if zp.overrun() {
                return Err("the iw44 chunk is truncated".into());
            }
        }
        Ok(())
    }

    fn picture(&self) -> Picture {
        let luma = self.luma.render(false);
        let rgb = match &self.chroma {
            Some((blue, red)) => {
                let (blue, red) = (blue.render(self.half), red.render(self.half));
                luma.iter()
                    .zip(blue.iter().zip(&red))
                    .flat_map(|(y, (b, r))| convert(i32::from(*y), i32::from(*b), i32::from(*r)))
                    .collect()
            }
            None => luma
                .iter()
                .flat_map(|y| {
                    let gray = u8::try_from(127 - i32::from(*y)).unwrap_or_default();
                    [gray; 3]
                })
                .collect(),
        };
        Picture {
            width: self.luma.width,
            height: self.luma.height,
            rgb,
        }
    }
}

fn convert(y: i32, b: i32, r: i32) -> [u8; 3] {
    let t1 = b >> 2;
    let t2 = r + (r >> 1);
    let t3 = y + 128 - t1;
    let channel = |value: i32| u8::try_from(value.clamp(0, 255)).unwrap_or_default();
    [
        channel(y + 128 + t2),
        channel(t3 - (t2 >> 1)),
        channel(t3 + (b << 1)),
    ]
}
