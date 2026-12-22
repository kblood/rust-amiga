//! Copying and clearing memory, in assembly for `ir2c`. The compiler calls these for every large assignment.
//!
//! They take the place of the weak ones in `compiler_builtins`. On BigMig 64000 bytes are cleared three times as fast
//! (`examples/speed`). The loops are assembly so that LLVM does not turn them into calls of the function they stand in.
//! No `move16`: it is not on every 68k, and gains little. No `movem.l`: on BigMig 64000 bytes took it 370 or 440 us,
//! depending on where they lay, and `move.l` always 393. The 68020 and later may read a `.l` at any address.

#[allow(improper_ctypes)]
unsafe extern "C" {
    // All of these: at least one round. The result is the address behind what was written, or the lowest one.
    #[link_name = "asm:1: move.b %d1,(%a0)+; subq.l #1,%d0; bne 1b|a0|a0,d1,d0|d0"]
    fn set_bytes(to: *mut u8, value: u32, n: usize) -> *mut u8;
    #[link_name = "asm:1: move.l %d1,(%a0)+; subq.l #1,%d0; bne 1b|a0|a0,d1,d0|d0"]
    fn set_longs(to: *mut u8, value: u32, n: usize) -> *mut u8;
    #[link_name = "asm:1: move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; subq.l #1,%d0; bne 1b|a0|a0,d1,d0|d0"]
    fn set_blocks(to: *mut u8, value: u32, n: usize) -> *mut u8;

    #[link_name = "asm:1: move.b (%a0)+,(%a1)+; subq.l #1,%d0; bne 1b|a1|a1,a0,d0|a0,d0"]
    fn copy_bytes(to: *mut u8, from: *const u8, n: usize) -> *mut u8;
    #[link_name = "asm:1: move.l (%a0)+,(%a1)+; subq.l #1,%d0; bne 1b|a1|a1,a0,d0|a0,d0"]
    fn copy_longs(to: *mut u8, from: *const u8, n: usize) -> *mut u8;
    #[link_name = "asm:1: move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; subq.l #1,%d0; bne 1b|a1|a1,a0,d0|a0,d0"]
    fn copy_blocks(to: *mut u8, from: *const u8, n: usize) -> *mut u8;

    // From the end down: both addresses are those behind the last byte.
    #[link_name = "asm:1: move.b -(%a0),-(%a1); subq.l #1,%d0; bne 1b|a1|a1,a0,d0|a0,d0"]
    fn back_bytes(to: *mut u8, from: *const u8, n: usize) -> *mut u8;
    #[link_name = "asm:1: move.l -(%a0),-(%a1); subq.l #1,%d0; bne 1b|a1|a1,a0,d0|a0,d0"]
    fn back_longs(to: *mut u8, from: *const u8, n: usize) -> *mut u8;
    #[link_name = "asm:1: move.l -(%a0),-(%a1); move.l -(%a0),-(%a1); move.l -(%a0),-(%a1); move.l -(%a0),-(%a1); move.l -(%a0),-(%a1); move.l -(%a0),-(%a1); move.l -(%a0),-(%a1); move.l -(%a0),-(%a1); subq.l #1,%d0; bne 1b|a1|a1,a0,d0|a0,d0"]
    fn back_blocks(to: *mut u8, from: *const u8, n: usize) -> *mut u8;
}

/// Below this many bytes it does not pay to look for an even start.
const SMALL: usize = 16;

#[unsafe(no_mangle)]
unsafe extern "C" fn memset(to: *mut u8, value: i32, mut n: usize) -> *mut u8 {
    let v = (value as u8 as u32).wrapping_mul(0x0101_0101);
    let mut p = to;
    // SAFETY: the pieces together have `n` bytes.
    unsafe {
        if n >= SMALL {
            let head = (p as usize).wrapping_neg() & 3;
            if head != 0 {
                p = set_bytes(p, v, head);
                n -= head;
            }
            if n >= 32 {
                p = set_blocks(p, v, n / 32);
                n %= 32;
            }
            if n >= 4 {
                p = set_longs(p, v, n / 4);
                n %= 4;
            }
        }
        if n != 0 {
            set_bytes(p, v, n);
        }
    }
    to
}

/// Goes upwards and reads each piece before it writes it, so `to` may also lie below `from` and overlap it.
#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(to: *mut u8, from: *const u8, mut n: usize) -> *mut u8 {
    let ahead = (from as usize).wrapping_sub(to as usize);
    let source = |p: *mut u8| p.wrapping_add(ahead) as *const u8;
    let mut p = to;
    // SAFETY: the pieces together have `n` bytes.
    unsafe {
        if n >= SMALL {
            let head = (p as usize).wrapping_neg() & 3;
            if head != 0 {
                p = copy_bytes(p, source(p), head);
                n -= head;
            }
            if n >= 32 {
                p = copy_blocks(p, source(p), n / 32);
                n %= 32;
            }
            if n >= 4 {
                p = copy_longs(p, source(p), n / 4);
                n %= 4;
            }
        }
        if n != 0 {
            copy_bytes(p, source(p), n);
        }
    }
    to
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memmove(to: *mut u8, from: *const u8, mut n: usize) -> *mut u8 {
    let ahead = (from as usize).wrapping_sub(to as usize);
    // SAFETY: `to` lies below `from`, or behind its end.
    if ahead.wrapping_neg() >= n {
        return unsafe { memcpy(to, from, n) };
    }
    let source = |p: *mut u8| p.wrapping_add(ahead) as *const u8;
    let mut p = to.wrapping_add(n);
    // SAFETY: the pieces together have `n` bytes, and go downwards because `to` lies above `from`.
    unsafe {
        if n >= SMALL {
            let tail = p as usize & 3;
            if tail != 0 {
                p = back_bytes(p, source(p), tail);
                n -= tail;
            }
            if n >= 32 {
                p = back_blocks(p, source(p), n / 32);
                n %= 32;
            }
            if n >= 4 {
                p = back_longs(p, source(p), n / 4);
                n %= 4;
            }
        }
        if n != 0 {
            back_bytes(p, source(p), n);
        }
    }
    to
}
