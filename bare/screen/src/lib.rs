//! Pictures on an Amiga without its operating system. The screen has two parts: an upper one, which may be wider than the screen and
//! scroll, and a lower one with 32 colours of its own, for a panel. Copper lists hold all colours, so that a fade or another light is
//! only a change of numbers. With two lists and two pictures by turns nothing flickers: draw, fill the list that is not shown, and
//! give it to [`next`].
#![no_std]

pub mod blit;
pub mod copper;
pub mod pointer;
pub mod text;

use amiga_bare::{chips, os, time};
use amiga_bare_format::Machine;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const MACHINE: Machine = if cfg!(feature = "aga") { Machine::Aga } else { Machine::A500 };
/// How many second halves a small picture has: the finer planes of the A1200 lie in a part of their own.
pub const MORE: usize = (MACHINE.finer() > 0) as usize;

/// The copper list for the next vertical blank; 0: it is shown already.
static NEXT: AtomicU32 = AtomicU32::new(0);

fn vertical_blank() {
    pointer::vertical_blank();
    let list = NEXT.load(Relaxed);
    if list != 0 {
        chips::set_long(chips::COP1LC, list);
        chips::set(chips::COPJMP1, 0); // the copper has begun with the old one
        NEXT.store(0, Relaxed);
    }
}

/// Black: the system's view is left for good. From now on the blitter runs, and [`begin`] shows the first list.
///
/// # Safety
/// Nobody else may draw.
#[inline(always)]
pub unsafe fn take() {
    unsafe {
        os::LoadView(core::ptr::null());
        os::WaitTOF();
        os::WaitTOF();
    }
    chips::set(chips::DMACON, 0x8240); // the blitter
}
/// The first copper list, and the pointer: see [`pointer::start`].
#[inline(always)]
pub fn begin(list: u32) {
    chips::set_long(chips::COP1LC, list);
    chips::set(chips::BEAMCON0, 0x0020); // fifty pictures a second, whatever the machine was built for
    chips::set(chips::DMACON, 0x83e0); // copper, bitplanes, blitter, sprites
    time::hook(0, vertical_blank);
}
/// Another copper list from the next vertical blank on.
#[inline(always)]
pub fn next(list: u32) {
    NEXT.store(list, Relaxed);
}
/// Until the list that was given to [`next`] is shown; the one before it can be changed then.
#[inline(always)]
pub fn shown() {
    while NEXT.load(Relaxed) != 0 {}
}
