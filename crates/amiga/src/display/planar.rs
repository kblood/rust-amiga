//! Convert 32 consecutive indexed pixels to a longword for each bitplane.

/// Update one bitmap's chunky shadow and visit only its dirty plane words.
pub(super) fn changed(
    pixels: &[u8], shadow: &mut [u8], width: usize, valid: bool, mut visit: impl FnMut(usize, usize, &[u8; 32]),
) {
    for (y, (row, old_row)) in pixels.chunks_exact(width).zip(shadow.chunks_exact_mut(width)).enumerate() {
        if valid && row == old_row {
            continue;
        }
        let groups = row.as_chunks::<32>().0.iter().zip(old_row.as_chunks_mut::<32>().0);
        for (x, (group, old)) in groups.enumerate() {
            if !valid || group != old {
                *old = *group;
                visit(x, y, group);
            }
        }
    }
}

#[inline]
fn exchange<const DISTANCE: usize, const SHIFT: u32, const MASK: u32>(words: &mut [u32]) {
    for pair in 0..words.len() / 2 {
        let a = pair % DISTANCE + pair / DISTANCE * (2 * DISTANCE);
        let b = a + DISTANCE;
        let bits = ((words[a] >> SHIFT) ^ words[b]) & MASK;
        words[a] ^= bits << SHIFT;
        words[b] ^= bits;
    }
}

#[inline]
pub(super) fn planes(pixels: &[u8; 32]) -> [u32; 8] {
    let (groups, _) = pixels.as_chunks::<4>();
    let mut words: [u32; 8] = core::array::from_fn(|i| u32::from_be_bytes(groups[7 - i]));
    // Exchange address bits between the word number and the bit within a word.
    // Reversing the groups above puts pixel 0 at the most significant end.
    exchange::<4, 16, 0x0000_ffff>(&mut words);
    exchange::<2, 8, 0x00ff_00ff>(&mut words);
    exchange::<1, 4, 0x0f0f_0f0f>(&mut words);
    exchange::<4, 2, 0x3333_3333>(&mut words);
    exchange::<2, 1, 0x5555_5555>(&mut words);
    [words[0], words[2], words[4], words[6], words[1], words[3], words[5], words[7]]
}

/// Transpose 16 colors and place each bit into two adjacent output pixels.
/// The caller supplies a row of exact pairs, so only even bytes are read.
#[inline]
pub(super) fn doubled_planes(pixels: &[u8; 32]) -> [u32; 8] {
    let mut words: [u32; 4] = core::array::from_fn(|i| {
        let x = 2 * (3 - i);
        u32::from_be_bytes([pixels[x], pixels[x + 8], pixels[x + 16], pixels[x + 24]])
    });
    // The byte groups carry the upper two bits of the pixel position.
    // Swap the word index with palette bits 2 and 1, leaving bit 0 interleaved.
    exchange::<2, 4, 0x0f0f_0f0f>(&mut words);
    exchange::<1, 2, 0x3333_3333>(&mut words);
    core::array::from_fn(|plane| ((words[plane / 2] >> (plane % 2)) & 0x5555_5555) * 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pixel_bit_reaches_its_plane() {
        for pixel in 0..32 {
            for plane in 0..8 {
                let mut pixels = [0; 32];
                pixels[pixel] = 1 << plane;
                let mut expected = [0; 8];
                expected[plane] = 1 << (31 - pixel);
                assert_eq!(planes(&pixels), expected);
            }
        }
    }

    #[test]
    fn shadows_are_independent_and_uninitialised_groups_are_always_written() {
        let mut pixels = [0; 128];
        let mut buffers = [[0; 128]; 2];
        let visit = |frame: &[u8], shadow: &mut [u8], valid| {
            let mut list = Vec::new();
            changed(frame, shadow, 64, valid, |x, y, _| list.push((x, y)));
            list
        };
        assert_eq!(visit(&pixels, &mut buffers[0], false).len(), 4);
        assert!(visit(&pixels, &mut buffers[0], true).is_empty());
        pixels[93] = 7;
        assert_eq!(visit(&pixels, &mut buffers[0], true), [(0, 1)]);
        assert_eq!(visit(&pixels, &mut buffers[1], false).len(), 4);
        assert!(visit(&pixels, &mut buffers[0], true).is_empty());
    }

    #[test]
    fn doubled_conversion_matches_general_conversion() {
        for pixel in 0..16 {
            for bit in 0..8 {
                let mut row = [0; 32];
                row[pixel * 2..pixel * 2 + 2].fill(1 << bit);
                assert_eq!(doubled_planes(&row), planes(&row));
            }
        }
        let row = core::array::from_fn(|i| ((i / 2) * 43) as u8);
        assert_eq!(doubled_planes(&row), planes(&row));
    }
}
