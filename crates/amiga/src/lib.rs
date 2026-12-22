//! Rust on classic AmigaOS (68k).
//!
//! ```ignore
//! #![no_std]
//! #![no_main]
//! amiga::main!(main);
//! fn main() {
//!     amiga::println!("Hello");
//! }
//! ```
#![no_std]

extern crate alloc;

#[cfg(feature = "rt")]
pub mod rt;
/// What programs with `std` need of it; the rest is in `std`.
#[cfg(not(feature = "rt"))]
pub mod rt {
    pub mod os;
    pub mod own {
        use core::ffi::c_void;
        pub type Close = unsafe extern "C" fn(usize);
        unsafe extern "C" {
            /// Notes that `close(value)` is to be called at the end. Null if there is no memory.
            pub safe fn amiga_own(close: Close, value: usize) -> *mut c_void;
            /// Forgets a note, because the caller closes the thing itself.
            pub fn amiga_disown(note: *mut c_void);
        }
    }
}

pub mod display;
pub mod intuition;
pub mod sound;

#[cfg(feature = "rt")]
mod no_std;
#[cfg(feature = "rt")]
pub use no_std::*;
