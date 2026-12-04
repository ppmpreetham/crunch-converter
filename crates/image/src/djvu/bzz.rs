use crunch_core::BoxError;

use super::zp::Zp;
use crate::config::MAX_BZZ_BYTES;

const MAX_BLOCK: usize = 4096 * 1024;
const CONTEXTS: usize = 300;
const RANKED: usize = 4;
const NEAR: usize = 3;
const SIZE_BITS: u32 = 24;
const RESCALE_LIMIT: u32 = 0x1000_0000;

pub fn decompress(input: &[u8]) -> Result<Vec<u8>, BoxError> {
    let mut zp = Zp::new(input);
    let mut contexts = [0u8; CONTEXTS];
    let mut output = Vec::new();
    loop {
        let size = usize::try_from(raw(&mut zp, SIZE_BITS))?;
        if size == 0 {
            return Ok(output);
        }
        if size > MAX_BLOCK || output.len() + size > MAX_BZZ_BYTES || zp.overrun() {
            return Err("the bzz stream is corrupt".into());
        }
        let (symbols, marker) = block(&mut zp, &mut contexts, size);
        output.extend(unsort(
            &symbols,
            marker.ok_or("the bzz block has no marker")?,
        )?);
    }
}

fn raw(zp: &mut Zp, bits: u32) -> u32 {
    let limit = 1 << bits;
    let mut n = 1;
    while n < limit {
        n = (n << 1) | u32::from(zp.decode_plain());
    }
    n - limit
}

fn binary(zp: &mut Zp, contexts: &mut [u8], bits: u32) -> usize {
    let limit = 1usize << bits;
    let mut n = 1usize;
    while n < limit {
        let bit = contexts
            .get_mut(n - 1)
            .is_some_and(|context| zp.decode(context));
        n = (n << 1) | usize::from(bit);
    }
    n - limit
}

fn block(zp: &mut Zp, contexts: &mut [u8; CONTEXTS], size: usize) -> (Vec<u8>, Option<usize>) {
    let shift = if zp.decode_plain() {
        1 + u32::from(zp.decode_plain())
    } else {
        0
    };
    let mut ranking = Ranking::new(shift);
    let mut symbols = vec![0u8; size];
    let mut marker = None;
    for (index, symbol) in symbols.iter_mut().enumerate() {
        if let Some(position) = rank(zp, contexts, ranking.near()) {
            *symbol = ranking.promote(position);
        } else {
            marker = Some(index);
            ranking.mark();
        }
    }
    (symbols, marker)
}

fn rank(zp: &mut Zp, contexts: &mut [u8; CONTEXTS], near: usize) -> Option<usize> {
    if contexts
        .get_mut(near)
        .is_some_and(|context| zp.decode(context))
    {
        return Some(0);
    }
    if contexts
        .get_mut(NEAR + near)
        .is_some_and(|context| zp.decode(context))
    {
        return Some(1);
    }
    let mut offset = 2 * NEAR;
    for bits in 1..=7u32 {
        let (head, tail) = contexts.split_at_mut(offset + 1);
        if head.last_mut().is_some_and(|context| zp.decode(context)) {
            return Some((1 << bits) + binary(zp, tail, bits));
        }
        offset += 1 << bits;
    }
    None
}

struct Ranking {
    order: [u8; 256],
    frequency: [u32; RANKED],
    increment: u32,
    shift: u32,
    last: usize,
}

impl Ranking {
    fn new(shift: u32) -> Self {
        let mut order = [0u8; 256];
        order
            .iter_mut()
            .zip(0u8..=255)
            .for_each(|(slot, value)| *slot = value);
        Self {
            order,
            frequency: [0; RANKED],
            increment: 4,
            shift,
            last: NEAR,
        }
    }

    fn near(&self) -> usize {
        self.last.min(NEAR - 1)
    }

    fn mark(&mut self) {
        self.last = 256;
    }

    fn promote(&mut self, position: usize) -> u8 {
        let symbol = self.order[position];
        self.last = position;
        self.increment += self.increment >> self.shift;
        if self.increment > RESCALE_LIMIT {
            self.increment >>= 24;
            self.frequency.iter_mut().for_each(|value| *value >>= 24);
        }
        let mut weight = self.increment;
        if let Some(previous) = self.frequency.get(position) {
            weight += previous;
        }
        let mut k = position;
        while k >= RANKED {
            self.order[k] = self.order[k - 1];
            k -= 1;
        }
        while k > 0 && weight >= self.frequency[k - 1] {
            self.order[k] = self.order[k - 1];
            self.frequency[k] = self.frequency[k - 1];
            k -= 1;
        }
        self.order[k] = symbol;
        self.frequency[k] = weight;
        symbol
    }
}

fn unsort(symbols: &[u8], marker: usize) -> Result<Vec<u8>, BoxError> {
    let size = symbols.len();
    if marker < 1 || marker >= size {
        return Err("the bzz block marker is misplaced".into());
    }
    let mut counts = [0usize; 256];
    let links: Vec<(u8, usize)> = symbols
        .iter()
        .enumerate()
        .map(|(index, &symbol)| {
            if index == marker {
                return (0, 0);
            }
            let slot = &mut counts[usize::from(symbol)];
            *slot += 1;
            (symbol, *slot - 1)
        })
        .collect();
    let mut starts = [0usize; 256];
    counts
        .iter()
        .zip(starts.iter_mut())
        .fold(1, |next, (count, start)| {
            *start = next;
            next + count
        });
    let mut output = vec![0u8; size - 1];
    let mut index = 0;
    for slot in output.iter_mut().rev() {
        let &(symbol, rank) = links.get(index).ok_or("the bzz block is corrupt")?;
        *slot = symbol;
        index = starts[usize::from(symbol)] + rank;
    }
    if index != marker {
        return Err("the bzz block is corrupt".into());
    }
    Ok(output)
}
