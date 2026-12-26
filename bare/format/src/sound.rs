//! Sounds and music for the four channels: all four play music, but sounds go first: one takes channel 3, a second one at once
//! takes 2. So the fourth voice of a piece should be the one that is missed least (the sea).
//!
//! A sound: 0..2 period, 2..4 length in words, 4 volume (0 to 64), 5 how many times it is played again, 6..8 0,
//! then signed samples. The first word is silence, for the channel stays on it at the end.
//!
//! Music: 0..2 ticks of a whole round, 2 number of waves, 3 number of voices (up to 4), 4..6 where the waves begin,
//! 6..14 where the notes of each voice begin, 14..16 0. Waves: 4 bytes each: where its samples begin (a word, from the beginning
//! of the part, even) and their length in words; a wave is repeated as long as its note lasts. Notes: see [`Note`]; a voice ends
//! with a note of period 0 and begins again when the round is over.

use crate::word;

/// The clock of the sound chip in a PAL Amiga; samples a second are this by the period.
pub const CLOCK: u32 = 3_546_895;
/// The shortest period that the chip can fetch.
pub const FASTEST: u16 = 124;

#[derive(Clone, Copy)]
pub struct Sound<'a>(pub &'a [u8]);

impl<'a> Sound<'a> {
    pub fn period(&self) -> u16 {
        word(self.0, 0)
    }
    pub fn volume(&self) -> u8 {
        self.0[4]
    }
    pub fn again(&self) -> u8 {
        self.0[5]
    }
    pub fn samples(&self) -> &'a [u8] {
        &self.0[8..8 + word(self.0, 2) as usize * 2]
    }
}

/// In place of [`Note::attack`]: the voice does not begin anew. Period and volume change at once, the wave at the end of the
/// round it is in.
pub const GO_ON: u8 = 255;

/// Eight bytes. Within `attack` ticks the volume rises from 0 to `volume`, then it falls by one every `fall` ticks; 0 holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    /// 0..2: ticks from the beginning of the last note of this voice, or of the round.
    pub wait: u16,
    /// 2..4: 0 ends the voice.
    pub period: u16,
    /// 4, 5, 6 (or [`GO_ON`]), 7
    pub wave: u8,
    pub volume: u8,
    pub attack: u8,
    pub fall: u8,
}
pub const NOTE: usize = 8;

#[derive(Clone, Copy)]
pub struct Music<'a>(pub &'a [u8]);

impl<'a> Music<'a> {
    pub fn round(&self) -> u16 {
        word(self.0, 0)
    }
    pub fn voices(&self) -> usize {
        self.0[3] as usize
    }
    pub fn wave(&self, nr: u8) -> &'a [u8] {
        let b = &self.0[word(self.0, 4) as usize + nr as usize * 4..];
        &self.0[word(b, 0) as usize..][..word(b, 2) as usize * 2]
    }
    pub fn note(&self, voice: usize, nr: usize) -> Note {
        let b = &self.0[word(self.0, 6 + voice * 2) as usize + nr * NOTE..][..NOTE];
        Note { wait: word(b, 0), period: word(b, 2), wave: b[4], volume: b[5], attack: b[6], fall: b[7] }
    }
}
