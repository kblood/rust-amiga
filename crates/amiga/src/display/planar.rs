//! Convert 32 consecutive indexed pixels to a longword for each bitplane.

/// Where one line of the picture goes: its first longword in each plane, and the bytes to the line below when that one
/// repeats it, else 0.
#[repr(C)]
pub(super) struct Rows {
    pub planes: [*mut u8; 8],
    pub twin: usize,
}

// Hand-written for the 68020: the compiler builds the words a byte at a time and keeps half of them on the stack,
// several times the work. Both do what `planes` and `doubled_planes` below do, to `groups` groups of 32 pixels, and
// leave a group alone whose pixels are those in `shadow`, unless `all` is not zero.
#[cfg(target_arch = "m68k")]
unsafe extern "C" {
    #[link_name = "asm:movem.l %d2-%d7/%a2-%a6,-(%sp); move.l %d1,-(%sp); move.l %d0,-(%sp); suba.l %a5,%a5; 1:; tst.l 4(%sp); bne.w 2f; move.l 0(%a0),%d0; cmp.l 0(%a1),%d0; bne.w 2f; move.l 4(%a0),%d0; cmp.l 4(%a1),%d0; bne.w 2f; move.l 8(%a0),%d0; cmp.l 8(%a1),%d0; bne.w 2f; move.l 12(%a0),%d0; cmp.l 12(%a1),%d0; bne.w 2f; move.l 16(%a0),%d0; cmp.l 16(%a1),%d0; bne.w 2f; move.l 20(%a0),%d0; cmp.l 20(%a1),%d0; bne.w 2f; move.l 24(%a0),%d0; cmp.l 24(%a1),%d0; bne.w 2f; move.l 28(%a0),%d0; cmp.l 28(%a1),%d0; bne.w 2f; bra.w 4f; 2:; movem.l (%a0),%d0-%d7; movem.l %d0-%d7,(%a1); move.w 14(%a0),%d0; swap %d0; move.w 30(%a0),%d0; move.w 12(%a0),%d4; swap %d4; move.w 28(%a0),%d4; move.w 10(%a0),%d1; swap %d1; move.w 26(%a0),%d1; move.w 8(%a0),%d5; swap %d5; move.w 24(%a0),%d5; move.w 6(%a0),%d2; swap %d2; move.w 22(%a0),%d2; move.w 4(%a0),%d6; swap %d6; move.w 20(%a0),%d6; move.w 2(%a0),%d3; swap %d3; move.w 18(%a0),%d3; move.w 0(%a0),%d7; swap %d7; move.w 16(%a0),%d7; move.l %d7,%a6; move.l %d0,%d7; lsr.l #8,%d7; eor.l %d2,%d7; and.l #0x00ff00ff,%d7; eor.l %d7,%d2; lsl.l #8,%d7; eor.l %d7,%d0; move.l %d1,%d7; lsr.l #8,%d7; eor.l %d3,%d7; and.l #0x00ff00ff,%d7; eor.l %d7,%d3; lsl.l #8,%d7; eor.l %d7,%d1; move.l %d4,%d7; lsr.l #8,%d7; eor.l %d6,%d7; and.l #0x00ff00ff,%d7; eor.l %d7,%d6; lsl.l #8,%d7; eor.l %d7,%d4; move.l %a6,%d7; move.l %d0,%a4; move.l %d5,%d0; lsr.l #8,%d0; eor.l %d7,%d0; and.l #0x00ff00ff,%d0; eor.l %d0,%d7; lsl.l #8,%d0; eor.l %d0,%d5; move.l %a4,%d0; move.l %d7,%a6; move.l %d0,%d7; lsr.l #4,%d7; eor.l %d1,%d7; and.l #0x0f0f0f0f,%d7; eor.l %d7,%d1; lsl.l #4,%d7; eor.l %d7,%d0; move.l %d2,%d7; lsr.l #4,%d7; eor.l %d3,%d7; and.l #0x0f0f0f0f,%d7; eor.l %d7,%d3; lsl.l #4,%d7; eor.l %d7,%d2; move.l %d4,%d7; lsr.l #4,%d7; eor.l %d5,%d7; and.l #0x0f0f0f0f,%d7; eor.l %d7,%d5; lsl.l #4,%d7; eor.l %d7,%d4; move.l %a6,%d7; move.l %d0,%a4; move.l %d6,%d0; lsr.l #4,%d0; eor.l %d7,%d0; and.l #0x0f0f0f0f,%d0; eor.l %d0,%d7; lsl.l #4,%d0; eor.l %d0,%d6; move.l %a4,%d0; move.l %d7,%a6; move.l %d0,%d7; lsr.l #2,%d7; eor.l %d4,%d7; and.l #0x33333333,%d7; eor.l %d7,%d4; lsl.l #2,%d7; eor.l %d7,%d0; move.l %d1,%d7; lsr.l #2,%d7; eor.l %d5,%d7; and.l #0x33333333,%d7; eor.l %d7,%d5; lsl.l #2,%d7; eor.l %d7,%d1; move.l %d2,%d7; lsr.l #2,%d7; eor.l %d6,%d7; and.l #0x33333333,%d7; eor.l %d7,%d6; lsl.l #2,%d7; eor.l %d7,%d2; move.l %a6,%d7; move.l %d0,%a4; move.l %d3,%d0; lsr.l #2,%d0; eor.l %d7,%d0; and.l #0x33333333,%d0; eor.l %d0,%d7; lsl.l #2,%d0; eor.l %d0,%d3; move.l %a4,%d0; move.l %d7,%a6; move.l %d0,%d7; lsr.l #1,%d7; eor.l %d2,%d7; and.l #0x55555555,%d7; eor.l %d7,%d2; add.l %d7,%d7; eor.l %d7,%d0; move.l %d1,%d7; lsr.l #1,%d7; eor.l %d3,%d7; and.l #0x55555555,%d7; eor.l %d7,%d3; add.l %d7,%d7; eor.l %d7,%d1; move.l %d4,%d7; lsr.l #1,%d7; eor.l %d6,%d7; and.l #0x55555555,%d7; eor.l %d7,%d6; add.l %d7,%d7; eor.l %d7,%d4; move.l %a6,%d7; move.l %d0,%a4; move.l %d5,%d0; lsr.l #1,%d0; eor.l %d7,%d0; and.l #0x55555555,%d0; eor.l %d0,%d7; add.l %d0,%d0; eor.l %d0,%d5; move.l %a4,%d0; movea.l 0(%a2),%a3; move.l %d0,(%a3,%a5.l); movea.l 4(%a2),%a3; move.l %d2,(%a3,%a5.l); movea.l 8(%a2),%a3; move.l %d4,(%a3,%a5.l); movea.l 12(%a2),%a3; move.l %d6,(%a3,%a5.l); movea.l 16(%a2),%a3; move.l %d1,(%a3,%a5.l); movea.l 20(%a2),%a3; move.l %d3,(%a3,%a5.l); movea.l 24(%a2),%a3; move.l %d5,(%a3,%a5.l); movea.l 28(%a2),%a3; move.l %d7,(%a3,%a5.l); tst.l 32(%a2); beq.w 4f; movea.l 32(%a2),%a4; adda.l %a5,%a4; movea.l 0(%a2),%a3; move.l %d0,(%a3,%a4.l); movea.l 4(%a2),%a3; move.l %d2,(%a3,%a4.l); movea.l 8(%a2),%a3; move.l %d4,(%a3,%a4.l); movea.l 12(%a2),%a3; move.l %d6,(%a3,%a4.l); movea.l 16(%a2),%a3; move.l %d1,(%a3,%a4.l); movea.l 20(%a2),%a3; move.l %d3,(%a3,%a4.l); movea.l 24(%a2),%a3; move.l %d5,(%a3,%a4.l); movea.l 28(%a2),%a3; move.l %d7,(%a3,%a4.l); 4:; lea 32(%a0),%a0; lea 32(%a1),%a1; addq.l #4,%a5; subq.l #1,(%sp); bne.w 1b; addq.l #8,%sp; movem.l (%sp)+,%d2-%d7/%a2-%a6||a0,a1,a2,d0,d1|d0,d1,a0,a1"]
    fn chunky_line(chunky: *const u8, shadow: *mut u8, rows: *const Rows, groups: usize, all: usize);
    #[link_name = "asm:movem.l %d2-%d7/%a2-%a6,-(%sp); move.l %d1,-(%sp); move.l %d0,-(%sp); suba.l %a5,%a5; movea.l 32(%a2),%a6; move.l #0x55555555,%d4; 1:; tst.l 4(%sp); bne.w 2f; move.l 0(%a0),%d0; cmp.l 0(%a1),%d0; bne.w 2f; move.l 4(%a0),%d0; cmp.l 4(%a1),%d0; bne.w 2f; move.l 8(%a0),%d0; cmp.l 8(%a1),%d0; bne.w 2f; move.l 12(%a0),%d0; cmp.l 12(%a1),%d0; bne.w 2f; move.l 16(%a0),%d0; cmp.l 16(%a1),%d0; bne.w 2f; move.l 20(%a0),%d0; cmp.l 20(%a1),%d0; bne.w 2f; move.l 24(%a0),%d0; cmp.l 24(%a1),%d0; bne.w 2f; move.l 28(%a0),%d0; cmp.l 28(%a1),%d0; bne.w 2f; bra.w 4f; 2:; movem.l (%a0),%d0-%d3/%d5-%d7/%a3; movem.l %d0-%d3/%d5-%d7/%a3,(%a1); move.b 6(%a0),%d0; lsl.w #8,%d0; move.b 14(%a0),%d0; swap %d0; move.b 22(%a0),%d0; lsl.w #8,%d0; move.b 30(%a0),%d0; move.b 4(%a0),%d1; lsl.w #8,%d1; move.b 12(%a0),%d1; swap %d1; move.b 20(%a0),%d1; lsl.w #8,%d1; move.b 28(%a0),%d1; move.b 2(%a0),%d2; lsl.w #8,%d2; move.b 10(%a0),%d2; swap %d2; move.b 18(%a0),%d2; lsl.w #8,%d2; move.b 26(%a0),%d2; move.b 0(%a0),%d3; lsl.w #8,%d3; move.b 8(%a0),%d3; swap %d3; move.b 16(%a0),%d3; lsl.w #8,%d3; move.b 24(%a0),%d3; move.l %d0,%d5; lsr.l #4,%d5; eor.l %d2,%d5; and.l #0x0f0f0f0f,%d5; eor.l %d5,%d2; lsl.l #4,%d5; eor.l %d5,%d0; move.l %d1,%d5; lsr.l #4,%d5; eor.l %d3,%d5; and.l #0x0f0f0f0f,%d5; eor.l %d5,%d3; lsl.l #4,%d5; eor.l %d5,%d1; move.l %d0,%d5; lsr.l #2,%d5; eor.l %d1,%d5; and.l #0x33333333,%d5; eor.l %d5,%d1; lsl.l #2,%d5; eor.l %d5,%d0; move.l %d2,%d5; lsr.l #2,%d5; eor.l %d3,%d5; and.l #0x33333333,%d5; eor.l %d5,%d3; lsl.l #2,%d5; eor.l %d5,%d2; move.l %a6,%d7; move.l %d0,%d5; and.l %d4,%d5; move.l %d5,%d6; add.l %d6,%d6; or.l %d6,%d5; movea.l 0(%a2),%a3; adda.l %a5,%a3; move.l %d5,(%a3); tst.l %d7; beq.b 3f; move.l %d5,(%a3,%d7.l); 3:; lsr.l #1,%d0; move.l %d0,%d5; and.l %d4,%d5; move.l %d5,%d6; add.l %d6,%d6; or.l %d6,%d5; movea.l 4(%a2),%a3; adda.l %a5,%a3; move.l %d5,(%a3); tst.l %d7; beq.b 3f; move.l %d5,(%a3,%d7.l); 3:; move.l %d1,%d5; and.l %d4,%d5; move.l %d5,%d6; add.l %d6,%d6; or.l %d6,%d5; movea.l 8(%a2),%a3; adda.l %a5,%a3; move.l %d5,(%a3); tst.l %d7; beq.b 3f; move.l %d5,(%a3,%d7.l); 3:; lsr.l #1,%d1; move.l %d1,%d5; and.l %d4,%d5; move.l %d5,%d6; add.l %d6,%d6; or.l %d6,%d5; movea.l 12(%a2),%a3; adda.l %a5,%a3; move.l %d5,(%a3); tst.l %d7; beq.b 3f; move.l %d5,(%a3,%d7.l); 3:; move.l %d2,%d5; and.l %d4,%d5; move.l %d5,%d6; add.l %d6,%d6; or.l %d6,%d5; movea.l 16(%a2),%a3; adda.l %a5,%a3; move.l %d5,(%a3); tst.l %d7; beq.b 3f; move.l %d5,(%a3,%d7.l); 3:; lsr.l #1,%d2; move.l %d2,%d5; and.l %d4,%d5; move.l %d5,%d6; add.l %d6,%d6; or.l %d6,%d5; movea.l 20(%a2),%a3; adda.l %a5,%a3; move.l %d5,(%a3); tst.l %d7; beq.b 3f; move.l %d5,(%a3,%d7.l); 3:; move.l %d3,%d5; and.l %d4,%d5; move.l %d5,%d6; add.l %d6,%d6; or.l %d6,%d5; movea.l 24(%a2),%a3; adda.l %a5,%a3; move.l %d5,(%a3); tst.l %d7; beq.b 3f; move.l %d5,(%a3,%d7.l); 3:; lsr.l #1,%d3; move.l %d3,%d5; and.l %d4,%d5; move.l %d5,%d6; add.l %d6,%d6; or.l %d6,%d5; movea.l 28(%a2),%a3; adda.l %a5,%a3; move.l %d5,(%a3); tst.l %d7; beq.b 3f; move.l %d5,(%a3,%d7.l); 3:; 4:; lea 32(%a0),%a0; lea 32(%a1),%a1; addq.l #4,%a5; subq.l #1,(%sp); bne.w 1b; addq.l #8,%sp; movem.l (%sp)+,%d2-%d7/%a2-%a6||a0,a1,a2,d0,d1|d0,d1,a0,a1"]
    fn doubled_line(chunky: *const u8, shadow: *mut u8, rows: *const Rows, groups: usize, all: usize);
}

/// Writes the changed groups of one line to the bitmap, and remembers them.
///
/// # Safety
/// `rows` must point at planes with room for the line, and for the one below when `twin` is set. `chunky` and `shadow`
/// hold the same whole number of groups, at least one.
#[cfg(target_arch = "m68k")]
#[inline]
pub(super) unsafe fn line(chunky: &[u8], shadow: &mut [u8], rows: &Rows, doubled: bool, all: bool) {
    let groups = chunky.len() / 32;
    if doubled {
        doubled_line(chunky.as_ptr(), shadow.as_mut_ptr(), rows, groups, usize::from(all));
    } else {
        chunky_line(chunky.as_ptr(), shadow.as_mut_ptr(), rows, groups, usize::from(all));
    }
}

/// The same in Rust, for the tests on other machines.
///
/// # Safety
/// As above.
#[cfg(not(target_arch = "m68k"))]
pub(super) unsafe fn line(chunky: &[u8], shadow: &mut [u8], rows: &Rows, doubled: bool, all: bool) {
    let groups = chunky.as_chunks::<32>().0.iter().zip(shadow.as_chunks_mut::<32>().0);
    for (x, (group, old)) in groups.enumerate() {
        if all || group != old {
            *old = *group;
            let words = if doubled { doubled_planes(group) } else { planes(group) };
            for (plane, bits) in rows.planes.into_iter().zip(words) {
                plane.add(x * 4).cast::<u32>().write_unaligned(bits.to_be());
                if rows.twin != 0 {
                    plane.add(x * 4 + rows.twin).cast::<u32>().write_unaligned(bits.to_be());
                }
            }
        }
    }
}

#[cfg(not(target_arch = "m68k"))]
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

#[cfg(not(target_arch = "m68k"))]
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
#[cfg(not(target_arch = "m68k"))]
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
    fn lines_write_only_changed_groups_and_their_twin() {
        let mut planes = [[0xaau8; 16]; 8];
        let rows = Rows { planes: core::array::from_fn(|i| planes[i].as_mut_ptr()), twin: 8 };
        let (mut picture, mut shadow) = ([0u8; 64], [0u8; 64]);
        picture[63] = 1;
        unsafe { line(&picture, &mut shadow, &rows, false, false) };
        assert_eq!(shadow, picture);
        assert_eq!(planes[0], [0xaa, 0xaa, 0xaa, 0xaa, 0, 0, 0, 1, 0xaa, 0xaa, 0xaa, 0xaa, 0, 0, 0, 1]);
        assert_eq!(planes[1][4..8], [0; 4]);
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
