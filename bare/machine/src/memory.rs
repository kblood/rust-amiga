//! All memory is taken at the start, in two pieces, and handed out one after another. What a room needs is given back at once.

use crate::os;
use core::mem::MaybeUninit;

/// What the system keeps for itself: trackdisk.device has its buffers already.
const LEFT_CHIP: u32 = 12 * 1024;
/// More if a file system still has to work for us.
const LEFT_OTHER: u32 = if cfg!(feature = "hdf") { 24 } else { 4 } * 1024;

pub struct Pool {
    from: *mut u8,
    size: usize,
    used: usize,
}

/// A state of a pool to which it can go back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark(usize);

impl Pool {
    /// None: there is not so much left. The place is a multiple of 8, as the A1200 wants it for pictures. Not cleared.
    pub fn take(&mut self, bytes: usize) -> Option<&'static mut [u8]> {
        let size = bytes.next_multiple_of(8);
        if size > self.size - self.used {
            return None;
        }
        // SAFETY: inside of the piece, and handed out once until `back`.
        let part = unsafe { core::slice::from_raw_parts_mut(self.from.add(self.used), bytes) };
        self.used += size;
        Some(part)
    }
    /// Place for something that is too large for the stack.
    pub fn place<T>(&mut self) -> Option<&'static mut MaybeUninit<T>> {
        const { assert!(align_of::<T>() <= 8) }
        // SAFETY: as large as it must be, and `MaybeUninit` may hold anything.
        self.take(size_of::<T>()).map(|b| unsafe { &mut *b.as_mut_ptr().cast() })
    }
    /// A pool of its own out of this one.
    pub fn part(&mut self, bytes: usize) -> Option<Pool> {
        self.take(bytes).map(|b| Pool { from: b.as_mut_ptr(), size: b.len() & !7, used: 0 })
    }
    pub fn mark(&self) -> Mark {
        Mark(self.used)
    }
    /// Gives back everything taken since.
    ///
    /// # Safety
    /// Nobody may use it any more, the chips included.
    pub unsafe fn back(&mut self, mark: Mark) {
        self.used = mark.0;
    }
    pub fn size(&self) -> usize {
        self.size
    }
    /// Whether the custom chips see it. On an A1200 without more memory they see all.
    pub fn seen(&self) -> bool {
        (self.from as usize) < 0x20_0000
    }
    pub fn free(&self) -> usize {
        self.size - self.used
    }
}

/// Exec's list: kinds of memory, each with its free pieces.
#[repr(C)]
struct Header {
    node: os::Node,
    attributes: u16,
    first: *mut Piece,
    lower: *mut u8,
    upper: *mut u8,
    free: u32,
}
#[repr(C)]
struct Piece {
    next: *mut Piece,
    bytes: u32,
}

pub(crate) unsafe fn take_all() -> (Pool, Pool) {
    unsafe {
        let chip = os::AvailMem(os::CHIP | os::LARGEST) & !7;
        // Where the boot block has put the program: the largest piece of that kind of memory.
        let here = &raw const HERE as *mut u8;
        let mut kind = *((os::exec() as *const u8).add(322) as *const *mut Header);
        while !(*kind).node.next.is_null() && !(here >= (*kind).lower && here < (*kind).upper) {
            kind = (*kind).node.next.cast();
        }
        let mut other = Pool { from: core::ptr::null_mut(), size: 0, used: 0 };
        if (*kind).attributes & os::CHIP as u16 == 0 {
            let (mut piece, mut best) = ((*kind).first, core::ptr::null_mut::<Piece>());
            while !piece.is_null() {
                if best.is_null() || (*piece).bytes > (*best).bytes {
                    best = piece;
                }
                piece = (*piece).next;
            }
            let size = (*best).bytes.saturating_sub(LEFT_OTHER) & !7;
            let from = os::AllocAbs(size, best.cast());
            if !from.is_null() {
                other = Pool { from, size: size as usize, used: 0 };
            }
        }
        // Without other memory the chip memory serves for both.
        let size = if other.size == 0 { chip / 2 & !7 } else { chip - LEFT_CHIP };
        let mut chip = Pool { from: os::AllocMem(size, os::CHIP), size: size as usize, used: 0 };
        if chip.from.is_null() {
            chip.size = 0;
        }
        if other.size == 0 {
            let size = (os::AvailMem(os::LARGEST) & !7).saturating_sub(LEFT_CHIP);
            other = Pool { from: os::AllocMem(size, 0), size: size as usize, used: 0 };
        }
        (chip, other)
    }
}

static HERE: u8 = 1;
