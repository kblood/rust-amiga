//! What lies on the disk of the example, and the numbers that packer and game share.
#![no_std]

use amiga_bare_format::disk;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    /// The wide picture, see `amiga_bare_format::picture`: sub 0 the five planes of both machines, sub 1 the finer ones of the A1200.
    Ground = 1,
    /// The palettes: sub 0 of the picture, sub 1 of the panel.
    Palette,
    /// A ball, [`BALL`] dots wide and high; sub as with the ground.
    Ball,
    Pointer,
    Letters,
    Sound,
    Music,
}

impl disk::Kind for Kind {
    const FORMAT: u16 = 1;
    // The same for both machines, and there is only one.
    const STAMP: Kind = Kind::Letters;
    fn number(self) -> u8 {
        self as u8
    }
}

/// The picture: twice as wide as the screen. The panel lies below it, behind a gap of [`GAP`] rows.
pub const WIDE: usize = 640;
pub const HIGH: usize = 160;
pub const GAP: usize = 4;
pub const PANEL: usize = 256 - HIGH - GAP;
pub const BALL: usize = 32;
/// Where the balls bounce.
pub const FLOOR: usize = 150;

/// Colours of the picture with a fixed meaning: the pointer has three from here on, and two lamps change by themselves.
pub const POINTER: u8 = 17;
pub const LAMPS: [u8; 2] = [30, 31];
/// Colours of the panel.
pub const DARK: u8 = 1;
pub const PALE: u8 = 2;
pub const GOLD: u8 = 3;
