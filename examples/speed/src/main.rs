//! Which way of clearing, copying and dividing is the fastest on this machine? For the 68040.
//!
//! Prints microseconds for 64000 bytes and nanoseconds for one division, and checks what each way has done.
//! `speed check` calls each only once, for an emulator. The functions are assembly for `ir2c`, see `REGCALL` there.
use std::hint::black_box;
use std::time::{Duration, Instant};

const BYTES: usize = 64000;
const WORDS: usize = BYTES / 4;

#[allow(improper_ctypes)]
unsafe extern "C" {
    #[link_name = "asm:1: move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; move.l %d1,(%a0)+; subq.l #1,%d0; bne 1b||a0,d1,d0|a0,d0"]
    fn set_moves(to: *mut u32, value: u32, blocks: u32);
    #[link_name = "asm:1: movem.l %d1-%d4,-(%a0); movem.l %d1-%d4,-(%a0); subq.l #1,%d0; bne 1b||a0,d1,d2,d3,d4,d0|a0,d0"]
    fn set_movem(end: *mut u32, a: u32, b: u32, c: u32, d: u32, blocks: u32);
    #[link_name = "asm:1: move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; move.l (%a0)+,(%a1)+; subq.l #1,%d0; bne 1b||a0,a1,d0|a0,a1,d0"]
    fn copy_moves(from: *const u32, to: *mut u32, blocks: u32);
    #[link_name = "asm:1: movem.l (%a0)+,%d1-%d7/%a2; movem.l %d1-%d7/%a2,(%a1); lea 32(%a1),%a1; subq.l #1,%d0; bne 1b||a0,a1,d0|a0,a1,d0,d1,d2,d3,d4,d5,d6,d7,a2"]
    fn copy_movem(from: *const u32, to: *mut u32, blocks: u32);
    #[link_name = "asm:1: move16 (%a0)+,(%a1)+; move16 (%a0)+,(%a1)+; subq.l #1,%d0; bne 1b||a0,a1,d0|a0,a1,d0"]
    fn copy_move16(from: *const u32, to: *mut u32, blocks: u32);
    #[link_name = "asm:divu.l %d2,%d1:%d0|d0|d0,d1,d2|d1"]
    safe fn divu(low: u32, high: u32, by: u32) -> u32;
}

/// The mean time of one call, from a fifth of a second of them.
fn time(mut f: impl FnMut()) -> Duration {
    f();
    if std::env::args().nth(1).is_some_and(|a| a == "check") {
        return Duration::ZERO;
    }
    let (start, mut n) = (Instant::now(), 0);
    while start.elapsed() < Duration::from_millis(200) {
        for _ in 0..8 {
            f();
        }
        n += 8;
    }
    start.elapsed() / n
}

fn numbers(f: impl Fn(u32, u32, u32) -> u32) -> u32 {
    let (mut sum, mut low) = (0u32, 1u32);
    for by in 1000..2000 {
        low = low.wrapping_mul(1664525).wrapping_add(1013904223);
        sum = sum.wrapping_add(f(low, by >> 1, by));
    }
    sum
}

#[repr(align(16))]
struct Area([u32; WORDS]);

fn main() {
    let new = || Box::new(Area([0; WORDS]));
    let (mut a, mut b) = (new(), new());
    let mut wrong = 0;
    let mut say = |name: &str, time: u128, right: bool| {
        println!("{name:<28}{time:>7}{}", if right { "" } else { "  WRONG" });
        wrong += !right as i32;
    };
    let blocks = (BYTES / 32) as u32;
    println!("64000 bytes: microseconds");
    let end = a.0.as_mut_ptr_range().end;
    let mut set = |name: &str, value: u8, f: &dyn Fn(*mut u32, u32)| {
        let p = a.0.as_mut_ptr();
        let t = time(|| f(black_box(p), u32::from_ne_bytes([value; 4])));
        // SAFETY: all of it is written.
        let right = unsafe { std::slice::from_raw_parts(black_box(p), WORDS) }.iter().all(|v| *v == u32::from_ne_bytes([value; 4]));
        say(name, t.as_micros(), right);
    };
    // SAFETY, here and below: the areas have `BYTES` bytes, a multiple of 32, and lie at multiples of 16.
    set("clear: Rust's library", 1, &|p, v| unsafe { p.cast::<u8>().write_bytes(v as u8, BYTES) });
    set("clear: 8 move.l", 2, &|p, v| unsafe { set_moves(p, v, blocks) });
    set("clear: movem.l", 3, &|_, v| unsafe { set_movem(end, v, v, v, v, blocks) });
    let mut copy = |name: &str, first: u32, f: &dyn Fn(*const u32, *mut u32)| {
        a.0.iter_mut().zip(first..).for_each(|(a, v)| *a = v);
        let (from, to) = (a.0.as_ptr(), b.0.as_mut_ptr());
        let t = time(|| f(black_box(from), black_box(to)));
        say(name, t.as_micros(), a.0 == black_box(&b).0);
    };
    copy("copy: Rust's library", 1, &|from, to| unsafe { to.copy_from_nonoverlapping(from, WORDS) });
    copy("copy: 8 move.l", 2, &|from, to| unsafe { copy_moves(from, to, blocks) });
    copy("copy: movem.l", 3, &|from, to| unsafe { copy_movem(from, to, blocks) });
    copy("copy: move16", 4, &|from, to| unsafe { copy_move16(from, to, blocks) });
    copy("copy: library, odd address", 5, &|from, to| unsafe {
        to.cast::<u8>().write(from.cast::<u8>().read());
        to.cast::<u8>().add(1).copy_from_nonoverlapping(from.cast::<u8>().add(1), BYTES - 1)
    });
    println!("small pieces from the library: nanoseconds");
    let mut small = |name: &str, to: usize, from: usize, n: usize| {
        let (to, from, n) = black_box((to, from, n));
        // SAFETY: far inside both areas.
        let (to, from) = unsafe { (b.0.as_mut_ptr().cast::<u8>().add(to), a.0.as_ptr().cast::<u8>().add(from)) };
        let t = time(|| (0..1000).for_each(|_| unsafe { black_box(to).copy_from_nonoverlapping(black_box(from), black_box(n)) }));
        // SAFETY: as above.
        let right = unsafe { std::slice::from_raw_parts(to, n) == std::slice::from_raw_parts(from, n) };
        say(name, t.as_nanos() / 1000, right);
        let t = time(|| (0..1000).for_each(|_| unsafe { black_box(to).write_bytes(7, black_box(n)) }));
        // SAFETY: as above.
        say("  the same, cleared", t.as_nanos() / 1000, unsafe { std::slice::from_raw_parts(to, n) }.iter().all(|v| *v == 7));
    };
    small("7 bytes", 0, 0, 7);
    small("16 bytes", 0, 0, 16);
    small("24 bytes", 4, 8, 24);
    small("24 bytes, odd source", 4, 9, 24);
    small("60 bytes", 4, 8, 60);
    small("200 bytes", 4, 8, 200);
    println!("64 by 32 bits: nanoseconds");
    let library = |low: u32, high: u32, by: u32| (((high as u64) << 32 | low as u64) / by as u64) as u32;
    let right = numbers(library);
    let nothing = time(|| _ = black_box(numbers(|low, high, by| low ^ high ^ by)));
    say("nothing, only the loop", nothing.as_nanos() / 1000, true);
    let mut divide = |name: &str, f: &dyn Fn(u32, u32, u32) -> u32| {
        let t = time(|| _ = black_box(numbers(f)));
        say(name, t.as_nanos() / 1000, numbers(f) == right);
    };
    divide("divide: Rust's library", &library);
    divide("divide: divu.l", &|low, high, by| divu(low, high, by));
    println!("{}", if wrong == 0 { "all right" } else { "FAULTS" });
    std::process::exit(if wrong == 0 { 0 } else { 10 });
}
