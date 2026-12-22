use crate::io::ErrorKind::{self, *};
use crate::sys::pal::{from_latin1, rt::os};
use crate::{fmt, ptr};

pub fn errno() -> i32 {
    unsafe { os::IoErr() }
}

pub fn is_interrupted(_code: i32) -> bool {
    false
}

/// The errors of dos.library.
pub fn decode_error_kind(code: i32) -> ErrorKind {
    match code {
        103 => OutOfMemory,
        114..=122 | 211 => InvalidInput,
        202 => ResourceBusy,
        203 => AlreadyExists,
        204 | 205 | 218 | 225 | 226 | 232 => NotFound,
        206 | 210 => InvalidFilename,
        209 => Unsupported,
        212 => NotADirectory, // an object of the wrong type
        213 => InvalidData,
        214 => ReadOnlyFilesystem,
        215 => CrossesDevices,
        216 => DirectoryNotEmpty,
        219 => InvalidInput,
        221 => StorageFull,
        222 | 223 | 224 => PermissionDenied,
        304 => Interrupted,
        _ => Uncategorized,
    }
}

/// The text dos.library has for it, in the language of the user.
pub fn format_error(code: i32, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let mut text = [0u8; 100];
    let n = unsafe { os::Fault(code, ptr::null(), text.as_mut_ptr(), text.len() as i32) };
    if n <= 0 {
        return write!(f, "AmigaDOS error {code}");
    }
    let n = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    f.write_str(from_latin1(text[..n].trim_ascii()).to_str().unwrap_or(""))
}
