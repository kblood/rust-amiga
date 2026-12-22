//! AmigaOS on 68k processors, without a C library. `rt` calls the libraries of the system.
#![deny(unsafe_op_in_unsafe_fn)]

#[allow(unsafe_op_in_unsafe_fn, dead_code, missing_docs, unreachable_pub, unused_macros, unused_imports)]
pub mod rt;

use crate::io;

pub unsafe fn init(_argc: isize, _argv: *const *const u8, _sigpipe: u8) {}

pub unsafe fn cleanup() {}

pub fn unsupported<T>() -> io::Result<T> {
    Err(unsupported_err())
}

pub fn unsupported_err() -> io::Error {
    io::Error::UNSUPPORTED_PLATFORM
}

/// AmigaOS calls 20 a failure.
pub fn abort_internal() -> ! {
    rt::task::exit(20)
}

/// The result of a function of dos.library that gives zero for failure.
pub fn cvt(ok: i32) -> io::Result<i32> {
    if ok == 0 { Err(last_error()) } else { Ok(ok) }
}

pub fn last_error() -> io::Error {
    io::Error::from_raw_os_error(unsafe { rt::os::IoErr() })
}

/// AmigaOS writes names and texts in Latin-1, Rust in UTF-8.
pub fn from_latin1(text: &[u8]) -> crate::ffi::OsString {
    text.iter().map(|c| *c as char).collect::<String>().into()
}

/// Latin-1 if the text has nothing but its characters, otherwise the bytes as they are.
pub fn to_latin1(text: &[u8]) -> Vec<u8> {
    match str::from_utf8(text) {
        Ok(s) if s.chars().all(|c| (c as u32) < 256) => s.chars().map(|c| c as u8).collect(),
        _ => text.to_vec(),
    }
}
