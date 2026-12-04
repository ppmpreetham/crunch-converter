use crunch_core::BoxError;

const SHIFT_WINDOW: usize = 64;

pub fn undiff2(buffer: &mut [i16], previous: &mut i16) {
    *previous = buffer.iter_mut().fold(*previous, |last, word| {
        *word = word.wrapping_add(last);
        *word
    });
}

pub fn undiff3(buffer: &mut [i16], previous: &mut i16) {
    let Some(&last) = buffer.last() else {
        return;
    };
    let mut above = last;
    for index in (1..buffer.len() - 1).rev() {
        let Some(&below) = buffer.get(index - 1) else {
            return;
        };
        if let Some(word) = buffer.get_mut(index) {
            *word = word.wrapping_add(floor_average(below, above));
            above = *word;
        }
    }
    if let [first, _, ..] = buffer {
        *first = first.wrapping_add(above >> 1);
    }
    *previous = last;
}

pub fn undiff4(buffer: &mut [i16], previous: &mut i16) {
    *previous = buffer.iter_mut().fold(*previous, |average, word| {
        let input = *word;
        *word = input.wrapping_add(average);
        average.wrapping_add(input / 2)
    });
}

pub fn unshift(buffer: &mut [i16], shifts: &[i16]) -> Result<(), BoxError> {
    buffer
        .chunks_mut(SHIFT_WINDOW)
        .zip(shifts)
        .try_for_each(|(chunk, shift)| {
            let shift = u32::try_from(*shift)
                .ok()
                .filter(|shift| *shift < i16::BITS)
                .ok_or("the compressed audio has an invalid shift")?;
            for word in chunk.iter_mut() {
                *word <<= shift;
            }
            Ok(())
        })
}

pub fn shift_windows(words: usize) -> usize {
    words.div_ceil(SHIFT_WINDOW)
}

fn floor_average(first: i16, second: i16) -> i16 {
    (first >> 1) + (second >> 1) + (first & second & 1)
}
