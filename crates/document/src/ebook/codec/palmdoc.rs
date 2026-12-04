const DISTANCE_MASK: u16 = 0x3fff;
const LENGTH_MASK: u16 = 0x7;
const MIN_MATCH: usize = 3;

pub fn decompress(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len().saturating_mul(2));
    let mut bytes = input.iter().copied();
    while let Some(code) = bytes.next() {
        match code {
            1..=8 => output.extend(bytes.by_ref().take(usize::from(code))),
            0 | 9..=0x7f => output.push(code),
            0xc0..=0xff => output.extend([b' ', code ^ 0x80]),
            0x80..=0xbf => {
                if let Some(next) = bytes.next() {
                    copy_match(&mut output, u16::from_be_bytes([code, next]));
                }
            }
        }
    }
    output
}

fn copy_match(output: &mut Vec<u8>, pair: u16) {
    let distance = usize::from((pair & DISTANCE_MASK) >> 3);
    let length = usize::from(pair & LENGTH_MASK) + MIN_MATCH;
    if distance == 0 || distance > output.len() {
        return;
    }
    (0..length).for_each(|_| {
        if let Some(&byte) = output.get(output.len() - distance) {
            output.push(byte);
        }
    });
}
