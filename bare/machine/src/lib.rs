//! The Amiga itself: Kickstart from 1.3 on, memory, disk, mouse, keys and the custom chips. Needs no Workbench; dos.library only
//! in the `hdf` build, which is started from a hard disk. Only calls of version 33 and 34; the program never gives the machine back.
//!
//! The program has a function `amiga_main`, which `start/start.s` calls with what [`start`] wants:
//!
//! ```ignore
//! #[unsafe(no_mangle)]
//! unsafe extern "C" fn amiga_main(request: *mut amiga_bare::os::Request) -> ! {
//!     let mut machine = unsafe { amiga_bare::start(request) };
//!     loop {}
//! }
//! ```
#![no_std]

use core::ffi::CStr;

pub mod chips;
#[cfg(not(feature = "hdf"))]
pub mod disk;
#[cfg(feature = "hdf")]
#[path = "hdf.rs"]
pub mod disk;
mod fault;
pub mod input;
pub mod memory;
pub mod os;
pub mod parts;
pub mod saves;
pub mod time;
pub mod told;

/// The name of the game, from `AMIGA_NAME` when it is compiled: in the system's lists, and of its image on the hard disk.
const GAME: &str = match option_env!("AMIGA_NAME") {
    Some(name) => name,
    None => "game",
};
const fn text<const N: usize>(parts: [&str; 3]) -> [u8; N] {
    let (mut out, mut at, mut p) = ([0; N], 0, 0);
    while p < 3 {
        let mut i = 0;
        while i < parts[p].len() {
            out[at] = parts[p].as_bytes()[i];
            (at, i) = (at + 1, i + 1);
        }
        p += 1;
    }
    out
}
const fn ended(bytes: &'static [u8]) -> &'static CStr {
    match CStr::from_bytes_with_nul(bytes) {
        Ok(name) => name,
        Err(_) => panic!("AMIGA_NAME has a zero in it"),
    }
}
pub(crate) const NAME: &CStr = ended(&text::<{ GAME.len() + 1 }>([GAME, "", ""]));
/// The file of the game's first disk in the folder it was started from, and where in it the number stands.
#[cfg(feature = "hdf")]
pub(crate) const IMAGE: [u8; GAME.len() + 7] = text([GAME, "-1.adf", ""]);
#[cfg(feature = "hdf")]
pub(crate) const IMAGE_NR: usize = GAME.len() + 1;

/// What the parts of the game get at the start.
pub struct Machine {
    /// Memory that the custom chips see: pictures, sprites, copper lists, samples, disk.
    pub chip: memory::Pool,
    /// The rest. On an A1200 without more memory it is a part of the same.
    pub other: memory::Pool,
    pub disk: disk::Disk,
}

/// Takes the machine over. `request`: what the boot block got from the system, for the disk device; the `hdf` build has none and does not look at it.
///
/// # Safety
/// Once, at the very start.
pub unsafe fn start(request: *mut os::Request) -> Machine {
    unsafe {
        os::open_graphics();
        let disk = disk::Disk::new(request);
        let (chip, other) = memory::take_all();
        time::start();
        input::start();
        Machine { disk, chip, other }
    }
}
