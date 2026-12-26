//! The mouse, read by hand in each vertical blank, and the keys, taken from input.device before anybody else sees them.

use crate::{chips, os};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicI32, AtomicU8, AtomicU16, Ordering::Relaxed};

/// A press, with the place of the pointer at that moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Left(i16, i16),
    Right(i16, i16),
    /// Raw code of a key, as on every Amiga keyboard: 0x45 is Escape, 0x40 the space bar.
    Key(u8),
}

static X: AtomicI32 = AtomicI32::new(160);
static Y: AtomicI32 = AtomicI32::new(100);
static COUNTERS: AtomicU16 = AtomicU16::new(0);
static BUTTONS: AtomicU8 = AtomicU8::new(0);

/// The last presses, written in interrupts and by input.device, read by the game.
const RING: usize = 16;
static FULL: AtomicU8 = AtomicU8::new(0);
static READ: AtomicU8 = AtomicU8::new(0);
static KINDS: [AtomicU8; RING] = [const { AtomicU8::new(0) }; RING];
static PLACES: [AtomicI32; RING] = [const { AtomicI32::new(0) }; RING];

/// Where the pointer is on the screen of 320 x 256.
pub fn mouse() -> (i16, i16) {
    (X.load(Relaxed) as i16, Y.load(Relaxed) as i16)
}

/// The next press; those that the game has no time for wait, up to fifteen.
pub fn press() -> Option<Press> {
    let nr = READ.load(Relaxed);
    if nr == FULL.load(Relaxed) {
        return None;
    }
    let (kind, place) = (KINDS[nr as usize % RING].load(Relaxed), PLACES[nr as usize % RING].load(Relaxed));
    READ.store((nr + 1) % RING as u8, Relaxed);
    let (x, y) = ((place >> 16) as i16, place as i16);
    Some(match kind {
        1 => Press::Left(x, y),
        2 => Press::Right(x, y),
        _ => Press::Key(place as u8),
    })
}

fn push(kind: u8, place: i32) {
    let nr = FULL.load(Relaxed);
    let next = (nr + 1) % RING as u8;
    if next != READ.load(Relaxed) {
        KINDS[nr as usize % RING].store(kind, Relaxed);
        PLACES[nr as usize % RING].store(place, Relaxed);
        FULL.store(next, Relaxed);
    }
}

/// In the vertical blank.
pub(crate) fn look() {
    let now = chips::get(chips::JOY0DAT);
    let last = COUNTERS.load(Relaxed);
    COUNTERS.store(now, Relaxed);
    let by = |shift: u16| ((now >> shift) as u8).wrapping_sub((last >> shift) as u8) as i8 as i32;
    let x = (X.load(Relaxed) + by(0)).clamp(0, 319);
    let y = (Y.load(Relaxed) + by(8)).clamp(0, 255);
    X.store(x, Relaxed);
    Y.store(y, Relaxed);
    // Both are low while they are pressed.
    let left = unsafe { (0xbfe001 as *const u8).read_volatile() } & 0x40 == 0;
    let right = chips::get(chips::POTGOR) & 0x400 == 0;
    let now = left as u8 | (right as u8) << 1;
    let new = now & !BUTTONS.load(Relaxed);
    BUTTONS.store(now, Relaxed);
    for (bit, kind) in [(1, 1), (2, 2)] {
        if new & bit != 0 {
            push(kind, x << 16 | y);
        }
    }
}

/// An event of input.device.
#[repr(C)]
struct Event {
    next: *const Event,
    class: u8,
    sub: u8,
    code: u16,
    qualifier: u16,
}

/// Called by input.device with all that has happened. A class of 1 is a key; its highest bit: it was let go.
#[unsafe(no_mangle)]
unsafe extern "C" fn input_events(mut event: *const Event) {
    unsafe {
        while !event.is_null() {
            if (*event).class == 1 {
                // 0x200: it only repeats.
                if (*event).code & 0x80 == 0 && (*event).qualifier & 0x200 == 0 {
                    os::Disable();
                    push(3, ((*event).code & 0x7f) as i32);
                    os::Enable();
                }
            }
            event = (*event).next;
        }
    }
}

struct Shared<T>(UnsafeCell<T>);
// SAFETY: written once, before the system gets it.
unsafe impl<T> Sync for Shared<T> {}
unsafe extern "C" {
    fn input_stub();
}
static PORT: Shared<os::Port> = Shared(UnsafeCell::new(os::Port::new()));
static REQUEST: Shared<os::Request> = Shared(UnsafeCell::new(os::Request::new()));
static HANDLER: Shared<os::Server> =
    Shared(UnsafeCell::new(os::Server { node: os::Node::new(2, 100, crate::NAME), data: core::ptr::null_mut(), code: input_stub }));

pub(crate) unsafe fn start() {
    unsafe {
        COUNTERS.store(chips::get(chips::JOY0DAT), Relaxed);
        let request = REQUEST.0.get();
        if os::Request::open(request, PORT.0.get(), c"input.device") {
            (*request).command = 9; // IND_ADDHANDLER
            (*request).data = HANDLER.0.get().cast();
            os::DoIO(request);
        }
    }
}
