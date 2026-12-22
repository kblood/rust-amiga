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

pub mod rt;

#[cfg(feature = "rt")]
mod no_std;
#[cfg(feature = "rt")]
pub use no_std::*;
