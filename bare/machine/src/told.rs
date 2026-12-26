//! What a program tells a test in an emulator: a table of words that the test finds in the memory by its first eight, see
//! `test/look.h`. And how much of the stack was never used.

use core::cell::UnsafeCell;
use core::ptr::read_volatile;

/// Words of [`Told`] that are the marks; those of the game come behind them.
pub const MARKS: usize = 8;

pub struct Told<const N: usize>(UnsafeCell<[u16; N]>);
// SAFETY: every access is a whole word, and only the program writes.
unsafe impl<const N: usize> Sync for Told<N> {}

impl<const N: usize> Told<N> {
    pub const fn new() -> Told<N> {
        Told(UnsafeCell::new([0; N]))
    }
    /// From now on a test finds it.
    pub fn begin(&self) {
        // Not as a constant in the program, where the test would find it too.
        for i in 0..MARKS as u16 {
            // SAFETY: `i` is there.
            self.set(i as usize, unsafe { read_volatile(&i) }.wrapping_mul(0x1b35) ^ 0x4a7d);
        }
    }
    pub fn set(&self, at: usize, value: u16) {
        // SAFETY: nobody else writes there; the test only reads.
        unsafe { self.0.get().cast::<u16>().add(at.min(N - 1)).write_volatile(value) }
    }
    pub fn get(&self, at: usize) -> u16 {
        unsafe { self.0.get().cast::<u16>().add(at.min(N - 1)).read_volatile() }
    }
    pub fn add(&self, at: usize, value: u16) {
        self.set(at, self.get(at).wrapping_add(value));
    }
}
impl<const N: usize> Default for Told<N> {
    fn default() -> Self {
        Told::new()
    }
}

unsafe extern "C" {
    /// In `start.s`: 10 KB, used from its end on.
    static mut stack: [u32; STACK_LONGS];
}
const STACK_LONGS: usize = 2560;
const PAINT: u32 = 0x5afe_57ac;

/// Paints the stack that is not used yet; the first thing in `amiga_main`. The first two KB are enough for what comes from there on.
pub fn paint() {
    for i in 0..STACK_LONGS - 512 {
        unsafe { (&raw mut stack).cast::<u32>().add(i).write_volatile(PAINT) }
    }
}
/// Bytes of the stack that nobody has used since [`paint`].
pub fn unused() -> usize {
    (0..STACK_LONGS).take_while(|i| unsafe { (&raw const stack).cast::<u32>().add(*i).read_volatile() } == PAINT).count() * 4
}
