//! Convert 32 consecutive indexed pixels to a longword for each bitplane.

#[inline]
fn exchange<const DISTANCE: usize, const SHIFT: u32, const MASK: u32>(words: &mut [u32; 8]) {
    for pair in 0..4 {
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
    let mut words = core::array::from_fn(|i| u32::from_be_bytes(groups[7 - i]));
    // Exchange address bits between the word number and the bit within a word.
    // Reversing the groups above puts pixel 0 at the most significant end.
    exchange::<4, 16, 0x0000_ffff>(&mut words);
    exchange::<2, 8, 0x00ff_00ff>(&mut words);
    exchange::<1, 4, 0x0f0f_0f0f>(&mut words);
    exchange::<4, 2, 0x3333_3333>(&mut words);
    exchange::<2, 1, 0x5555_5555>(&mut words);
    [words[0], words[2], words[4], words[6], words[1], words[3], words[5], words[7]]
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
}
