//! Letters. A row of text is first drawn as dots in one plane, then the blitter paints with it.

use amiga_bare_format::letters::{FIRST, Face, Letters, ROWS};

unsafe extern "C" {
    /// In `start.s`: lays 12 rows of eight dots into rows that are `step` bytes from each other.
    fn letter(rows: *const u8, to: *mut u8, step: usize, shift: usize);
}

/// Draws from dot `x` on and tells where the next letter would begin. Letters that would end behind dot `end` are left out.
///
/// # Safety
/// `to`: 12 rows of `row` bytes at an even address, with two bytes to spare behind them.
pub unsafe fn draw(to: *mut u8, row: usize, letters: &Letters, face: Face, mut x: usize, end: usize, text: &[u8]) -> usize {
    let (wide, rows) = letters.face(face);
    for &c in text {
        let nr = c.wrapping_sub(FIRST) as usize;
        let nr = if nr < wide.len() { nr } else { 0 };
        let w = wide[nr] as usize;
        if x + w > end {
            break;
        }
        if nr != 0 {
            // SAFETY: the letter is there, and so is the place.
            unsafe { letter(rows.as_ptr().add(nr * ROWS), to.add(x / 16 * 2), row, x % 16) }
        }
        x += w + 1;
    }
    x
}

/// How many letters of a text fit into so many dots, without breaking a word if that can be. What follows begins with a space,
/// by which one sees that it belongs to the row above.
pub fn fit(letters: &Letters, face: Face, text: &[u8], wide: usize) -> usize {
    let (widths, (mut x, mut space)) = (letters.face(face).0, (0, 0));
    for (i, &c) in text.iter().enumerate() {
        if c == b' ' {
            space = i;
        }
        x += Letters::one(widths, c) + 1;
        if x > wide + 1 {
            return if space > 0 { space } else { i };
        }
    }
    text.len()
}
