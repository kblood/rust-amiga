//! Memory: free lists by size on top of large pieces from exec's `AllocMem`.
//!
//! `AllocMem` itself searches a list under `Forbid` and leaves holes; programs with many small
//! blocks need something faster. Everything still allocated goes back to AmigaOS at the end.
use super::os::*;
use core::ptr::null_mut;

/// Sizes 8 to 64 in steps of 8, then four steps for each doubling up to `LARGEST`, or as far as `lists` says.
const LARGEST: usize = 32768;
const CLASSES: usize = 8 + 9 * 4;
const FIRST_PIECE: u32 = 128 << 10;
const LAST_PIECE: u32 = 2 << 20;

#[repr(C)]
struct Big {
    next: *mut Big,
    prev: *mut Big,
    size: u32,
    pad: u32,
}

struct Heap {
    free: [*mut u8; CLASSES],
    at: *mut u8,
    left: usize,
    piece: u32,
    big: *mut Big,
}

#[allow(non_upper_case_globals)]
unsafe extern "C" {
    /// Set by `amiga-ld --heap-lists=BYTES`: at most `LARGEST`, and the same all the time.
    static amiga_heap_lists: u32;
}
/// Blocks up to this size come from the lists, larger ones from AmigaOS.
#[inline]
fn lists() -> usize {
    unsafe { amiga_heap_lists as usize }
}

static mut HEAP: Heap =
    Heap { free: [null_mut(); CLASSES], at: null_mut(), left: 0, piece: FIRST_PIECE, big: null_mut() };

#[inline]
fn class(size: usize) -> usize {
    if size <= 64 {
        return size.saturating_sub(1) >> 3;
    }
    let top = (size - 1).ilog2(); // 6 and more
    ((top as usize - 6) << 2) + (((size - 1) >> (top - 2)) & 3) + 8
}

#[inline]
fn class_size(c: usize) -> usize {
    if c < 8 { (c + 1) << 3 } else { (5 + ((c - 8) & 3)) << (((c - 8) >> 2) + 4) }
}

/// `Forbid` keeps other tasks out. Only needed once there are any.
struct Alone(bool);
impl Alone {
    #[inline]
    fn new() -> Self {
        let many = super::MANY_TASKS.load(core::sync::atomic::Ordering::Relaxed);
        if many {
            unsafe { Forbid() }
        }
        Alone(many)
    }
}
impl Drop for Alone {
    #[inline]
    fn drop(&mut self) {
        if self.0 {
            unsafe { Permit() }
        }
    }
}

unsafe fn big(size: usize, flags: u32) -> *mut u8 {
    let Some(total) = size.checked_add(size_of::<Big>() + 7) else { return null_mut() };
    let total = total as u32 & !7;
    let b = AllocMem(total, MEMF_PUBLIC | flags) as *mut Big;
    if b.is_null() {
        return null_mut();
    }
    let h = &mut *(&raw mut HEAP);
    b.write(Big { next: h.big, prev: null_mut(), size: total, pad: 0 });
    if !h.big.is_null() {
        (*h.big).prev = b;
    }
    h.big = b;
    b.add(1) as *mut u8
}

unsafe fn free_big(p: *mut u8) {
    let h = &mut *(&raw mut HEAP);
    let b = (p as *mut Big).sub(1);
    let (next, prev) = ((*b).next, (*b).prev);
    if !next.is_null() {
        (*next).prev = prev;
    }
    if prev.is_null() {
        h.big = next;
    } else {
        (*prev).next = next;
    }
    FreeMem(b as *mut u8, (*b).size);
}

unsafe fn small(size: usize) -> *mut u8 {
    let c = class(size);
    let h = &mut *(&raw mut HEAP);
    let p = h.free[c];
    if !p.is_null() {
        h.free[c] = *(p as *mut *mut u8);
        return p;
    }
    let size = class_size(c);
    if h.left < size {
        // The rest of the old piece becomes free blocks.
        while h.left >= 8 {
            let mut c = class(h.left);
            if class_size(c) > h.left {
                c -= 1;
            }
            let s = class_size(c);
            *(h.at as *mut *mut u8) = h.free[c];
            h.free[c] = h.at;
            h.at = h.at.add(s);
            h.left -= s;
        }
        let p = big(h.piece as usize - size_of::<Big>(), 0);
        if p.is_null() {
            return big(size, 0); // perhaps there is still room for this one
        }
        h.at = p;
        h.left = h.piece as usize - size_of::<Big>();
        h.piece = (h.piece * 2).min(LAST_PIECE);
    }
    let p = h.at;
    h.at = p.add(size);
    h.left -= size;
    p
}

/// # Safety
/// As for `GlobalAlloc::alloc`.
pub unsafe fn alloc(size: usize, align: usize) -> *mut u8 {
    let _alone = Alone::new();
    if align <= 8 {
        return if size <= lists() { small(size) } else { big(size, 0) };
    }
    // The true address stands in front of the block.
    let Some(total) = size.checked_add(align) else { return null_mut() };
    let p = if total <= lists() { small(total) } else { big(total, 0) };
    if p.is_null() {
        return p;
    }
    let q = ((p as usize + align) & !(align - 1)) as *mut u8;
    *(q as *mut *mut u8).sub(1) = p;
    q
}

/// # Safety
/// As for `GlobalAlloc::alloc_zeroed`.
pub unsafe fn alloc_zeroed(size: usize, align: usize) -> *mut u8 {
    if align <= 8 && size > lists() {
        let _alone = Alone::new();
        return big(size, MEMF_CLEAR);
    }
    let p = alloc(size, align);
    if !p.is_null() {
        p.write_bytes(0, size);
    }
    p
}

/// # Safety
/// As for `GlobalAlloc::dealloc`.
pub unsafe fn free(mut p: *mut u8, mut size: usize, align: usize) {
    let _alone = Alone::new();
    if align > 8 {
        p = *(p as *mut *mut u8).sub(1);
        size += align;
    }
    if size <= lists() {
        let h = &mut *(&raw mut HEAP);
        let c = class(size);
        *(p as *mut *mut u8) = h.free[c];
        h.free[c] = p;
    } else {
        free_big(p);
    }
}

/// # Safety
/// As for `GlobalAlloc::realloc`.
pub unsafe fn realloc(p: *mut u8, old: usize, align: usize, new: usize) -> *mut u8 {
    if align <= 8 && old.max(new) <= lists() && class(old) == class(new) {
        return p;
    }
    let q = alloc(new, align);
    if !q.is_null() {
        q.copy_from_nonoverlapping(p, old.min(new));
        free(p, old, align);
    }
    q
}

/// Gives everything back. Nothing allocated may be used afterwards.
pub unsafe fn free_all() {
    let h = &mut *(&raw mut HEAP);
    let mut b = h.big;
    h.big = null_mut();
    h.free = [null_mut(); CLASSES];
    h.left = 0;
    while !b.is_null() {
        let next = (*b).next;
        FreeMem(b as *mut u8, (*b).size);
        b = next;
    }
}
