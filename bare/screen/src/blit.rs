//! Pictures in chip memory and what the blitter does with them. Everything here but [`own`] wants the blitter to be ours.

use crate::{MACHINE, MORE};
use amiga_bare::{chips::*, memory::Pool, os};
use amiga_bare_format::SHARED;

/// Rows of all planes one after another: plane 0 of row 0, plane 1 of row 0, ...
#[derive(Clone, Copy, Debug)]
pub struct Bitmap {
    pub from: *mut u8,
    pub width: usize,
    pub high: usize,
    pub planes: usize,
    /// Bytes from one plane to the next.
    pub row: usize,
}

/// What a page has more than it shows, behind each row and before the first: there lies what stands out at its sides.
const SPARE: usize = if matches!(crate::MACHINE, amiga_bare_format::Machine::Aga) { 8 } else { 2 };

impl Bitmap {
    pub fn new(chip: &mut Pool, width: usize, high: usize, planes: usize) -> Option<Bitmap> {
        let row = crate::MACHINE.row(width);
        let from = chip.take(row * planes * high)?.as_mut_ptr();
        Some(Bitmap { from, width, high, planes, row })
    }
    /// A picture on which something may stand out at the sides.
    pub fn page(chip: &mut Pool, width: usize, high: usize) -> Option<Bitmap> {
        let (row, planes) = (crate::MACHINE.row(width) + SPARE, crate::MACHINE.planes());
        let from = chip.take(Bitmap::page_bytes(width, high))?;
        Some(Bitmap { from: from[8..].as_mut_ptr(), width, high, planes, row })
    }
    pub const fn page_bytes(width: usize, high: usize) -> usize {
        8 + (crate::MACHINE.row(width) + SPARE) * crate::MACHINE.planes() * high
    }
    pub fn size(&self) -> usize {
        self.row * self.planes * self.high
    }
    /// The bytes, for unpacking a ground into them.
    ///
    /// # Safety
    /// Nobody else may write there at the same time.
    pub unsafe fn bytes(&self) -> &'static mut [u8] {
        unsafe { core::slice::from_raw_parts_mut(self.from, self.size()) }
    }
    /// Address of a plane of a row.
    #[inline]
    pub fn plane(&self, y: usize, plane: usize) -> u32 {
        address(self.from) + ((y * self.planes + plane) * self.row) as u32
    }
    /// A box in one colour.
    pub fn fill(&self, x: usize, y: usize, w: usize, h: usize, colour: u8) {
        let (first, last) = (x / 16, (x + w - 1) / 16);
        let words = last - first + 1;
        wait();
        set(BLTCON1, 0);
        set(BLTADAT, 0xffff);
        set_long(BLTAFWM, (0xffffu32 >> (x % 16)) << 16 | !(0x7fffu32 >> ((x + w - 1) % 16)) & 0xffff);
        let step = (self.row * self.planes - words * 2) as u16;
        set(BLTCMOD, step);
        set(BLTDMOD, step);
        let mut to = self.plane(y, 0) + first as u32 * 2;
        for p in 0..self.planes {
            wait();
            set(BLTCON0, 0x0300 | paint(colour, p));
            set_long(BLTCPT, to);
            set_long(BLTDPT, to);
            set(BLTSIZE, (h << 6 | words) as u16);
            to += self.row as u32;
        }
    }
}

/// What the blitter does with a plane where A has a dot: sets it for this colour, or takes it away.
#[inline]
fn paint(colour: u8, plane: usize) -> u16 {
    if colour >> plane & 1 != 0 { 0xfa } else { 0x0a }
}

/// The blitter is ours from here to [`give`]. Between the two nobody may read from the disk.
pub fn own() {
    unsafe { os::OwnBlitter() }
    wait();
}
pub fn give() {
    wait();
    unsafe { os::DisownBlitter() }
}

/// Until the blitter is done. Meanwhile it gets all the time of the memory.
#[inline(never)]
pub fn wait() {
    // The first look may come too early on the oldest chips.
    get(DMACONR);
    if get(DMACONR) & 0x4000 != 0 {
        set(DMACON, 0x8400);
        while get(DMACONR) & 0x4000 != 0 {}
        set(DMACON, 0x0400);
    }
}

/// Copies a box between two pictures with the same number of planes. `first` and `words`: 16 dots each.
pub fn copy(from: &Bitmap, to: &Bitmap, first: usize, y: usize, words: usize, h: usize) {
    // One blit has at most 1024 rows.
    let most = 1024 / from.planes;
    let (mut y, end) = (y, y + h);
    while y < end {
        let rows = (end - y).min(most);
        wait();
        set(BLTCON0, 0x09f0);
        set(BLTCON1, 0);
        set_long(BLTAFWM, 0xffff_ffff);
        set(BLTAMOD, (from.row - words * 2) as u16);
        set(BLTDMOD, (to.row - words * 2) as u16);
        set_long(BLTAPT, from.plane(y, 0) + first as u32 * 2);
        set_long(BLTDPT, to.plane(y, 0) + first as u32 * 2);
        set(BLTSIZE, ((rows * from.planes) << 6 | words & 63) as u16);
        y += rows;
    }
}

/// A small picture in chip memory: its rows as in a part, and a mask of one plane. For words the dots are one plane too.
#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    /// The first five planes, and where the finer ones are.
    pub dots: u32,
    pub finer: [u32; MORE],
    pub mask: u32,
    pub words: usize,
    pub rows: usize,
}

/// The piece of a stamp that lies on a page, and where.
struct Piece {
    shift: u16,
    masks: u32,
    left: usize,
    top: usize,
    words: usize,
    rows: usize,
    to: u32,
}

fn clip(page: &Bitmap, words: usize, rows: usize, x: i16, y: i16) -> Option<Piece> {
    let (first, shift) = (x >> 4, (x & 15) as u16);
    let end = first + words as i16;
    // One word on each side is spare.
    let left = (-1 - first).max(0);
    let last = (end + (shift != 0) as i16).min(page.row as i16 / 2);
    let top = (-y).max(0);
    let low = (y + rows as i16).min(page.high as i16);
    if last <= first + left || low <= y + top {
        return None;
    }
    Some(Piece {
        shift: shift << 12,
        // The word that takes what was pushed out on the right has no dots of its own.
        masks: if last > end { 0xffff_0000 } else { 0xffff_ffff },
        left: left as usize * 2,
        top: top as usize,
        words: (last - first - left) as usize,
        rows: (low - y - top) as usize,
        to: page.plane((y + top) as usize, 0).wrapping_add_signed((first + left) as i32 * 2),
    })
}

/// Lays a picture down, whatever of it is on the page.
pub fn draw(page: &Bitmap, stamp: &Stamp, x: i16, y: i16) {
    let Some(c) = clip(page, stamp.words, stamp.rows, x, y) else { return };
    let (row, used) = (stamp.words * 2, c.words * 2);
    let step = (page.row * page.planes - used) as u16;
    wait();
    set(BLTCON0, c.shift | 0x0fca); // where the mask is, the picture; else what was there
    set(BLTCON1, c.shift);
    set_long(BLTAFWM, c.masks);
    set(BLTAMOD, row.wrapping_sub(used) as u16);
    set(BLTBMOD, (row * SHARED).wrapping_sub(used) as u16);
    set(BLTCMOD, step);
    set(BLTDMOD, step);
    let mask = stamp.mask + (c.top * row + c.left) as u32;
    let mut dots = stamp.dots + (c.top * row * SHARED + c.left) as u32;
    let mut to = c.to;
    let size = (c.rows << 6 | c.words) as u16;
    for p in 0..page.planes {
        wait();
        if MORE > 0 && p == SHARED {
            dots = stamp.finer[0] + (c.top * row * MACHINE.finer() + c.left) as u32;
            set(BLTBMOD, (row * MACHINE.finer()).wrapping_sub(used) as u16);
        }
        set_long(BLTCPT, to);
        set_long(BLTBPT, dots);
        set_long(BLTAPT, mask);
        set_long(BLTDPT, to);
        set(BLTSIZE, size);
        dots += row as u32;
        to += page.row as u32;
    }
}

/// Paints the dots of one plane with a colour.
pub fn ink(page: &Bitmap, dots: u32, words: usize, rows: usize, x: i16, y: i16, colour: u8) {
    strip(page, dots, words * 2, words, rows, x, y, colour);
}
/// The same with rows that are `row` bytes from each other.
pub fn strip(page: &Bitmap, dots: u32, row: usize, words: usize, rows: usize, x: i16, y: i16, colour: u8) {
    let Some(c) = clip(page, words, rows, x, y) else { return };
    let step = (page.row * page.planes - c.words * 2) as u16;
    wait();
    set(BLTCON1, 0);
    set_long(BLTAFWM, c.masks);
    set(BLTAMOD, row.wrapping_sub(c.words * 2) as u16);
    set(BLTCMOD, step);
    set(BLTDMOD, step);
    let dots = dots + (c.top * row + c.left) as u32;
    let mut to = c.to;
    for p in 0..page.planes {
        wait();
        set(BLTCON0, c.shift | 0x0b00 | paint(colour, p));
        set_long(BLTCPT, to);
        set_long(BLTAPT, dots);
        set_long(BLTDPT, to);
        set(BLTSIZE, (c.rows << 6 | c.words) as u16);
        to += page.row as u32;
    }
}

/// The mask of a picture: where any of the first five planes has a dot. The finer ones have none of their own.
pub fn mask(stamp: &Stamp) {
    let (planes, row) = (SHARED, stamp.words * 2);
    let step = (row * (planes - 1)) as u16;
    let plane = |p: usize| stamp.dots + (p.min(planes - 1) * row) as u32;
    wait();
    set(BLTCON0, 0x0ffe); // A or B or C
    set(BLTCON1, 0);
    set_long(BLTAFWM, 0xffff_ffff);
    set(BLTAMOD, step);
    set(BLTBMOD, step);
    set(BLTCMOD, step);
    set(BLTDMOD, 0);
    let mut p = 0;
    while p < planes {
        wait();
        set_long(BLTAPT, plane(p));
        set_long(BLTBPT, plane(p + 1));
        if p == 0 {
            set_long(BLTCPT, plane(2));
            p = 3;
        } else {
            set(BLTCMOD, 0);
            set_long(BLTCPT, stamp.mask);
            p += 2;
        }
        set_long(BLTDPT, stamp.mask);
        set(BLTSIZE, (stamp.rows << 6 | stamp.words) as u16);
    }
}

/// Puts the edge around the dots of one plane into `stamp.mask`. Two rows above the dots and two below are empty, and two dots on
/// the right. The mask gets two rows less; its dots belong one to the right of it and one below.
pub fn edge(stamp: &Stamp) {
    let row = stamp.words as u32 * 2;
    wait();
    set(BLTCON0, 0x1ffe); // three beside each other: A one to the right, B two, C as it is
    set(BLTCON1, 0x2000);
    set_long(BLTAFWM, 0xffff_ffff);
    for r in [BLTAMOD, BLTBMOD, BLTCMOD, BLTDMOD] {
        set(r, 0);
    }
    for (step, rows) in [(0, stamp.rows), (row, stamp.rows - 2)] {
        wait();
        let from = if step == 0 { stamp.dots } else { stamp.mask };
        set_long(BLTAPT, from);
        set_long(BLTBPT, from + step);
        set_long(BLTCPT, from + 2 * step);
        set_long(BLTDPT, stamp.mask);
        set(BLTSIZE, (rows << 6 | stamp.words) as u16);
        wait();
        // And three below each other.
        set(BLTCON0, 0x0ffe);
        set(BLTCON1, 0);
    }
}

/// Lays `count` columns of dots of one word somewhere else, over nothing. `rows`: of all planes. The rows of both begin `from_row`
/// and `to_row` bytes from each other; `x` counts dots from the beginning of the row. The blitter may reach one word before a row
/// or behind it and puts back what was there when it read: a row of one word would lose what the row before it got.
pub fn columns(from: u32, from_row: usize, x: usize, count: usize, to: u32, to_row: usize, to_x: usize, rows: usize) {
    let (bit, out) = (x % 16, to_x as i32 - (x % 16) as i32);
    let mask = (0xffffu32 >> bit) & !(0xffffu32 >> bit >> count);
    let shift = (out & 15) as u16;
    let words = 1 + (shift != 0) as usize;
    wait();
    set(BLTCON0, shift << 12 | 0x0bfa);
    set(BLTCON1, 0);
    // A second word has only what was pushed out of the first one.
    set_long(BLTAFWM, mask << 16 | if words == 1 { mask } else { 0 });
    set(BLTAMOD, (from_row - words * 2) as u16);
    set(BLTCMOD, (to_row.wrapping_sub(words * 2)) as u16);
    set(BLTDMOD, (to_row.wrapping_sub(words * 2)) as u16);
    let to = to.wrapping_add_signed((out >> 4) * 2);
    set_long(BLTAPT, from + (x / 16 * 2) as u32);
    set_long(BLTCPT, to);
    set_long(BLTDPT, to);
    set(BLTSIZE, (rows << 6 | words) as u16);
}
