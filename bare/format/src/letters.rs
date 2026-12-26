//! Two sizes of letters.
//!
//! | bytes | |
//! |---|---|
//! | 0 | first code, always 32 |
//! | 1 | number of letters `n` |
//! | 2..4 | 0 |
//! | then twice, `Big` and `Small`: | `n` widths, then `n` x 12 rows |
//!
//! A row is one byte, the left dot is its highest bit. Row 2 is the top of a capital: two rows above it for rings and marks, seven
//! and a tail of up to three below. Between two letters lies one dot; the space has a width and no dots. Texts are bytes: codes
//! from 32 to 126 are ASCII, further letters of the story follow as 127, 128, ... in the order in which the packer met them.

pub const ROWS: usize = 12;
/// Rows above the top of a capital.
pub const ABOVE: usize = 2;
pub const FIRST: u8 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Face {
    /// Spoken words, the sentence, choices. Capitals 7 high.
    Big = 0,
    /// Labels. Capitals 6 high.
    Small = 1,
}

impl Face {
    /// From one line to the next.
    pub const fn line(self) -> usize {
        match self {
            Face::Big => 11,
            Face::Small => 9,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Letters<'a>(pub &'a [u8]);

impl<'a> Letters<'a> {
    /// All widths, and all rows of all letters.
    pub fn face(&self, face: Face) -> (&'a [u8], &'a [u8]) {
        let n = self.0[1] as usize;
        let b = &self.0[4 + face as usize * n * (1 + ROWS)..];
        (&b[..n], &b[n..n + n * ROWS])
    }
    /// Width and rows of a letter.
    pub fn letter(&self, face: Face, code: u8) -> (usize, &'a [u8]) {
        let (wide, rows) = self.face(face);
        let nr = (code.wrapping_sub(FIRST) as usize) % wide.len();
        (wide[nr] as usize, &rows[nr * ROWS..][..ROWS])
    }
    /// Width of a letter; what is not there is as wide as the first one, a space.
    #[inline]
    pub fn one(wide: &[u8], code: u8) -> usize {
        *wide.get(code.wrapping_sub(FIRST) as usize).unwrap_or(&wide[0]) as usize
    }
    /// Dots from the first to the last.
    pub fn width(&self, face: Face, text: &[u8]) -> usize {
        let wide = self.face(face).0;
        text.iter().map(|c| Self::one(wide, *c) + 1).sum::<usize>().saturating_sub(1)
    }
}
