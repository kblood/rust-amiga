//! What every program needs: calls to AmigaOS, start and end, memory, console, clock.
//!
//! Uses only `core` and nothing of the rest of this crate: `std` for AmigaOS is built from the
//! same files.
pub mod clock;
pub mod console;
pub mod heap;
mod mem;
pub mod os;
pub mod own;
pub mod start;
pub mod task;

/// Set as soon as the program starts a second task.
pub static MANY_TASKS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
