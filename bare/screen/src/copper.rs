//! The copper list: colours, where the pictures lie, and the change from the upper part of the screen, which may scroll, to the lower one.

use crate::{MACHINE, blit::Bitmap};
use amiga_bare::{chips::*, memory::Pool};
use amiga_bare_format::{Machine, WIDE};
use core::marker::PhantomData;

/// How a game divides the screen, and its numbers of colours with a fixed meaning.
pub trait Layout {
    /// Rows of the upper part, and empty ones below it in which the copper changes the colours: 4 at least. The two together at most
    /// 211, for the copper counts the lines of the beam only to 255.
    const HIGH: usize;
    const GAP: usize;
    /// The first of the three colours of sprite 0. Only 17 is one that the chip shows.
    const POINTER: u8;
    /// Two colours of the upper part that change by themselves, see [`Colours::voices`].
    const VOICES: [u8; 2];
}

/// First line and first dot of the picture on a PAL screen.
pub const TOP: usize = 44;
pub const LEFT: usize = 128;
const AGA: bool = matches!(MACHINE, Machine::Aga);
/// What is fetched at a time, in dots.
const FETCH: usize = if AGA { 64 } else { 16 };
/// Where the last fetch of a line begins: that one is still made.
const LAST: u16 = if AGA { 0xb8 } else { 0xd0 };
/// Words of a list, with room to spare.
const LONG: usize = if AGA { 1420 } else { 260 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Upper,
    Lower,
}

pub struct List<L> {
    words: &'static mut [u16],
    used: usize,
    /// Where the values begin that change.
    colours: [usize; 2],
    picture: usize,
    /// The colours that are written there now.
    written: [Colours; 2],
    layout: PhantomData<L>,
}

/// A palette as it lies in a part, how dark it is, 0 clear to 64 black, and the colours of the two voices, 0x00RRGGBB, which keep
/// their light.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Colours {
    pub palette: *const u8,
    pub count: usize,
    pub fade: u8,
    pub voices: [u32; 2],
    /// The pointer keeps its light too. In the upper part its colours are also in the pictures and must go out with them.
    pub pointer: bool,
}

impl Colours {
    pub fn new(palette: &[u8], fade: u8, voices: [u32; 2]) -> Colours {
        Colours { palette: palette.as_ptr(), count: palette.len() / MACHINE.colour_bytes(), fade, voices, pointer: false }
    }
    pub fn with_pointer(self) -> Colours {
        Colours { pointer: true, ..self }
    }
}

const fn planes_on(count: usize) -> u16 {
    // Colour, and on the A1200 the fourth bit of the number.
    0x0200 | ((count & 7) as u16) << 12 | ((count >> 3) as u16) << 4
}
/// The bank of 32 colours and which half of each: the A1200 takes eight bits a colour in two writes.
const fn bank(nr: usize, low: bool) -> u16 {
    0x0c00 | (nr as u16) << 13 | (low as u16) << 9
}

impl<L: Layout> List<L> {
    pub fn new(chip: &mut Pool, lower: &Bitmap, sprites: [u32; 2]) -> Option<List<L>> {
        const { assert!(L::GAP >= 4 && L::HIGH + L::GAP + TOP <= 255) }
        let bytes = chip.take(LONG * 2)?;
        // SAFETY: the pool gives even addresses.
        let words = unsafe { core::slice::from_raw_parts_mut(bytes.as_mut_ptr().cast::<u16>(), LONG) };
        let mut l = List { words, used: 0, colours: [0; 2], picture: 0, written: [Colours::new(&[], 0, [0; 2]); 2], layout: PhantomData };
        if AGA {
            l.put(FMODE, 3);
            l.put(BPLCON4, 0x0011);
        }
        l.put(DIWSTRT, 0x2c81);
        l.put(DIWSTOP, 0x2cc1);
        l.put(BPLCON2, 0x0024);
        l.put(BPLCON0, planes_on(0));
        for i in 0..8 {
            l.long(SPR0PT + i * 4, sprites[(i > 0) as usize]);
        }
        l.colours[0] = l.used;
        for b in 0..MACHINE.colours() / 32 {
            l.colour_moves(b, false);
            if AGA {
                l.colour_moves(b, true);
            }
        }
        l.picture = l.used;
        // A fetch from the beginning of the line would take the pointer its time, even without planes.
        for (r, v) in [(BPLCON1, 0), (DDFSTRT, 0x38), (DDFSTOP, LAST), (BPL1MOD, 0), (BPL2MOD, 0)] {
            l.put(r, v);
        }
        for p in 0..MACHINE.planes() {
            l.long(BPL1PT + p * 4, 0);
        }
        // Until a picture is there, none of its planes is on.
        l.put(BPLCON0, planes_on(0));
        l.wait(TOP + L::HIGH);
        l.put(BPLCON0, planes_on(0));
        l.open(TOP + L::HIGH);
        let (start, more, shift) = fetch(0);
        l.put(BPLCON1, shift);
        l.put(DDFSTRT, start);
        l.put(DDFSTOP, LAST);
        let step = (lower.row * lower.planes - WIDE / 8 - more) as u16;
        l.put(BPL1MOD, step);
        l.put(BPL2MOD, step);
        for p in 0..lower.planes {
            l.long(BPL1PT + p * 4, lower.plane(0, p));
        }
        l.open(TOP + L::HIGH + 1);
        l.colours[1] = l.used;
        l.colour_moves(0, false);
        l.open(TOP + L::HIGH + 2);
        if AGA {
            l.colour_moves(0, true);
        }
        l.open(TOP + L::HIGH + 3);
        l.wait(TOP + L::HIGH + L::GAP);
        l.put(BPLCON0, planes_on(lower.planes));
        l.push(0xffff);
        l.push(0xfffe);
        Some(l)
    }

    fn push(&mut self, word: u16) {
        // The copper may be reading.
        unsafe { (&raw mut self.words[self.used]).write_volatile(word) }
        self.used += 1;
    }
    fn put(&mut self, register: usize, value: u16) {
        self.push(register as u16);
        self.push(value);
    }
    fn long(&mut self, register: usize, value: u32) {
        self.put(register, (value >> 16) as u16);
        self.put(register + 2, value as u16);
    }
    /// Until the beginning of a line of the beam. Line 255 needs a step of its own; it lies below everything we wait for.
    fn wait(&mut self, line: usize) {
        self.push((line as u16) << 8 | 1);
        self.push(0xff00);
    }
    /// For a line without planes, just before its first dot: only then the pointer is seen in it.
    fn open(&mut self, line: usize) {
        self.push((line as u16) << 8 | 0x31);
        self.push(0xfffe);
        self.put(BPL1DAT, 0);
    }
    fn colour_moves(&mut self, b: usize, low: bool) {
        if AGA {
            self.put(BPLCON3, bank(b, low));
        }
        for c in 0..32 {
            self.put(COLOR00 + c * 2, 0);
        }
    }
    fn set(&mut self, at: usize, value: u16) {
        unsafe { (&raw mut self.words[at + 1]).write_volatile(value) }
    }

    /// Writes a palette, if it is not there yet.
    pub fn colours(&mut self, part: Part, new: Colours) {
        if core::mem::replace(&mut self.written[part as usize], new) == new {
            return;
        }
        // SAFETY: a palette stays where it is as long as it is shown.
        let palette = unsafe { core::slice::from_raw_parts(new.palette, new.count * MACHINE.colour_bytes()) };
        let first = self.colours[part as usize];
        // In the lower one's a line is opened between the two halves.
        let low = if part == Part::Lower { 70 } else { 66 };
        let light = 64 - new.fade.min(64) as u16;
        for (i, c) in palette.chunks_exact(MACHINE.colour_bytes()).enumerate() {
            let fixed = new.pointer && (L::POINTER as usize..L::POINTER as usize + 3).contains(&i);
            let voice = L::VOICES.iter().position(|w| *w as usize == i).filter(|_| part == Part::Upper);
            let light = if fixed || voice.is_some() { 64 } else { light };
            let c = match voice {
                Some(v) if AGA => new.voices[v],
                Some(v) => new.voices[v] >> 12 & 0xf00 | new.voices[v] >> 8 & 0xf0 | new.voices[v] >> 4 & 15,
                None if AGA => u32::from_be_bytes([c[0], c[1], c[2], c[3]]),
                None => u16::from_be_bytes([c[0], c[1]]) as u32,
            };
            let dim = |v: u32| if light == 64 { v as u16 } else { v as u16 * light >> 6 };
            if AGA {
                let (r, g, b) = (dim(c >> 16 & 255), dim(c >> 8 & 255), dim(c & 255));
                let at = first + (i / 32) * 132 + 2 + (i % 32) * 2;
                self.set(at, (r & 0xf0) << 4 | g & 0xf0 | b >> 4);
                self.set(at + low, (r & 15) << 8 | (g & 15) << 4 | b & 15);
            } else {
                self.set(first + i * 2, dim(c >> 8 & 15) << 8 | dim(c >> 4 & 15) << 4 | dim(c & 15));
            }
        }
    }

    /// Which picture is the upper part, and from which dot on one sees it.
    pub fn upper(&mut self, page: &Bitmap, camera: usize) {
        let (start, more, shift) = fetch(if page.width > WIDE { camera + FETCH } else { 0 });
        let step = (page.row * page.planes - WIDE / 8 - more) as u16;
        let at = self.picture;
        for (i, v) in [shift, start, LAST, step, step].into_iter().enumerate() {
            self.set(at + i * 2, v);
        }
        let left = if more > 0 { camera.next_multiple_of(FETCH) / 8 } else { 0 };
        for p in 0..page.planes {
            let from = page.plane(0, p) + left as u32 - more as u32;
            self.set(at + 10 + p * 4, (from >> 16) as u16);
            self.set(at + 12 + p * 4, from as u16);
        }
        self.set(at + 10 + page.planes * 4, planes_on(page.planes));
    }

    /// Nothing in the upper part: one empty row (address, bytes) again and again. With its planes on, the pointer is seen on the oldest chips too.
    pub fn dark(&mut self, row: u32) {
        let (start, _, shift) = fetch(0);
        let step = -(WIDE as i16 / 8) as u16;
        for (i, v) in [shift, start, LAST, step, step].into_iter().enumerate() {
            self.set(self.picture + i * 2, v);
        }
        for p in 0..MACHINE.planes() {
            self.set(self.picture + 10 + p * 4, (row >> 16) as u16);
            self.set(self.picture + 12 + p * 4, row as u16);
        }
        self.set(self.picture + 10 + MACHINE.planes() * 4, planes_on(MACHINE.planes()));
        self.written[Part::Upper as usize].count = 0;
    }

    pub fn address(&self) -> u32 {
        address(self.words.as_ptr())
    }
}

/// Where the fetch of a line begins, how many bytes are fetched beyond the 40 that are seen, and the fine shift. A picture that
/// scrolls (`camera` not 0) needs one fetch more, to the left of the first dot; on the A1200 it costs all sprites but the first.
fn fetch(camera: usize) -> (u16, usize, u16) {
    if camera == 0 {
        return (0x38, 0, 0);
    }
    let shift = (camera.wrapping_neg() % FETCH) as u16;
    // Four bits as on the A500, two more for 16 and 32 dots, the same for even and odd planes.
    let one = shift & 15 | (shift & 0x30) << 6;
    (0x38 - (FETCH / 2) as u16, FETCH / 8, one | one << 4)
}
