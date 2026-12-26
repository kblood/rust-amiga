//! What a packer writes on the PC and the program reads on the Amiga. Everything is big-endian, whole numbers only, no allocation.
#![cfg_attr(not(test), no_std)]

pub mod disk;
pub mod letters;
pub mod lz4;
pub mod picture;
pub mod sound;

/// Bitplanes of a picture that both machines show: the whole picture in 32 colours. The A1200 has three more, which only say which
/// finer colour lies behind each: its number is that of the A500 + 32 x (0 to 7). They are parts of their own.
pub const SHARED: usize = 5;

/// The two machines. One disk is for both, with a program and a list of parts for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Machine {
    A500 = 0,
    Aga = 1,
}

impl Machine {
    /// Bitplanes of a picture.
    pub const fn planes(self) -> usize {
        match self {
            Machine::A500 => SHARED,
            Machine::Aga => 8,
        }
    }
    /// Those that only this machine has.
    pub const fn finer(self) -> usize {
        self.planes() - SHARED
    }
    /// Colours of a palette, and its size: 0x0RGB words or 0x00RRGGBB longs.
    pub const fn colours(self) -> usize {
        1 << self.planes()
    }
    pub const fn colour_bytes(self) -> usize {
        match self {
            Machine::A500 => 2,
            Machine::Aga => 4,
        }
    }
    /// Bytes of one plane of one row of a picture so wide. The A1200 fetches eight bytes at a time.
    pub const fn row(self, dots: usize) -> usize {
        match self {
            Machine::A500 => dots.div_ceil(16) * 2,
            Machine::Aga => dots.div_ceil(64) * 8,
        }
    }
    /// Bytes of a picture on the screen. On the disk its rows are those of the A500 for both.
    pub const fn picture(self, dots: usize, high: usize) -> usize {
        self.row(dots) * self.planes() * high
    }
}

/// Dots of a row of the screen.
pub const WIDE: usize = 320;
/// Ticks a second: one for each picture of the beam.
pub const TICKS: u32 = 50;

/// A pointer for sprite 0: the dot that points (x, y), 0, 0, then its rows of two words.
pub const POINTER_ROWS: usize = 16;
pub const POINTER_BYTES: usize = 4 + POINTER_ROWS * 4;

/// A word at a place that may be odd, which a 68000 can not read at once.
#[inline]
pub fn word(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}
#[inline]
pub fn long(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
