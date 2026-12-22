pub use super::common::Args;
use crate::ffi::CStr;
use crate::sys::pal::{from_latin1, rt};

pub fn args() -> Args {
    let a = rt::start::args();
    // SAFETY: the start-up code has made `argc` strings that live until the end.
    let text = |i| unsafe { CStr::from_ptr((*a.argv.add(i)).cast()) };
    Args::new((0..a.argc as usize).map(|i| from_latin1(text(i).to_bytes())).collect())
}
