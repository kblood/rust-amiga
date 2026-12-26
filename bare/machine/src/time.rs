//! The vertical blank, fifty times a second: time, mouse, and what the parts of the game do in it.

use crate::{chips, input, os};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering::Relaxed};

static TICKS: AtomicU32 = AtomicU32::new(0);
/// Called in every vertical blank, first the screen, then the sound. They must be short, and safe beside the rest of the game.
pub static HOOKS: [AtomicPtr<()>; 2] = [const { AtomicPtr::new(core::ptr::null_mut()) }; 2];

pub fn hook(nr: usize, f: fn()) {
    HOOKS[nr].store(f as *mut (), Relaxed);
}

/// Pictures of the beam since the start.
#[inline]
pub fn ticks() -> u32 {
    TICKS.load(Relaxed)
}

/// Time in lines of the beam, 64 microseconds each, 313 a tick. To measure with.
pub fn lines() -> u32 {
    loop {
        let before = ticks();
        let beam = unsafe { ((0xdff000 + chips::VPOSR) as *const u32).read_volatile() };
        if ticks() == before {
            return before * 313 + (beam >> 8 & 0x1ff);
        }
    }
}

pub fn wait_tick() {
    let now = ticks();
    while ticks() == now {}
}

struct Shared<T>(UnsafeCell<T>);
// SAFETY: written once before the system gets it.
unsafe impl<T> Sync for Shared<T> {}

unsafe extern "C" {
    fn vertical_blank_stub();
}
static SERVER: Shared<os::Server> =
    Shared(UnsafeCell::new(os::Server { node: os::Node::new(2, 10, crate::NAME), data: core::ptr::null_mut(), code: vertical_blank_stub }));

pub(crate) unsafe fn start() {
    unsafe { os::AddIntServer(5, SERVER.0.get()) }
}

#[unsafe(no_mangle)]
extern "C" fn vertical_blank() {
    TICKS.store(TICKS.load(Relaxed).wrapping_add(1), Relaxed);
    input::look();
    for hook in &HOOKS {
        let f = hook.load(Relaxed);
        if !f.is_null() {
            // SAFETY: only `hook` writes there.
            unsafe { core::mem::transmute::<*mut (), fn()>(f)() }
        }
    }
}
