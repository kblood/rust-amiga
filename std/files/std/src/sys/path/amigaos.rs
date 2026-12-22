//! Paths as AmigaOS has them, with some help for programs that think of Unix.
//!
//! `Work:dir/file` is absolute. A slash at the start, or two in a row, mean the parent directory.
//! `.` and `..` do not exist in AmigaOS; they are translated when a path goes to the system.
//! There is no `Prefix`: `Work:` is part of the first component.
use crate::ffi::{CString, OsStr};
use crate::path::{Path, PathBuf, Prefix};
use crate::sys::pal::to_latin1;
use crate::{env, io};

path_separator_bytes!(b'/');

pub const HAS_PREFIXES: bool = false;

#[inline]
pub const fn is_verbatim_sep(b: u8) -> bool {
    is_sep_byte(b)
}

#[inline]
pub fn parse_prefix(_: &OsStr) -> Option<Prefix<'_>> {
    None
}

pub(crate) fn is_absolute(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().contains(&b':')
}

pub fn with_native_path<T>(path: &Path, f: &dyn Fn(&Path) -> io::Result<T>) -> io::Result<T> {
    f(path)
}

/// Volume with its colon (may be empty), and the parts after it; an empty part means "up".
fn parts(path: &[u8]) -> (&[u8], Vec<&[u8]>) {
    let (volume, rest) = match path.iter().position(|c| *c == b':') {
        Some(n) => (&path[..=n], &path[n + 1..]),
        None => (&path[..0], path),
    };
    // "Work:/x" comes from joining "Work:" and "x".
    let rest = if volume.is_empty() { rest } else { rest.strip_prefix(b"/").unwrap_or(rest) };
    let mut out = Vec::new();
    let mut rest = rest.strip_suffix(b"/").filter(|r| !r.ends_with(b"/") && !r.is_empty()).unwrap_or(rest);
    while !rest.is_empty() {
        let n = rest.iter().position(|c| *c == b'/');
        let part = &rest[..n.unwrap_or(rest.len())];
        rest = &rest[n.map_or(rest.len(), |n| n + 1)..];
        match part {
            b"." => {}
            b"" | b".." => match out.last() {
                Some(last) if !<[u8]>::is_empty(last) => drop(out.pop()),
                _ => out.push(b"" as &[u8]),
            },
            _ => out.push(part),
        }
    }
    (volume, out)
}

/// The path in the form and the characters of AmigaOS.
pub fn native(path: &Path) -> io::Result<CString> {
    let bytes = path.as_os_str().as_encoded_bytes();
    if bytes.is_empty() {
        return Err(io::const_error!(io::ErrorKind::NotFound, "the path is empty"));
    }
    let bytes = to_latin1(bytes);
    let (volume, parts) = parts(&bytes);
    let mut out = volume.to_vec();
    for (i, p) in parts.iter().enumerate() {
        out.extend_from_slice(p);
        if p.is_empty() || i + 1 < parts.len() {
            out.push(b'/');
        }
    }
    CString::new(out).map_err(|_| io::const_error!(io::ErrorKind::InvalidInput, "the path has a zero byte in it"))
}

pub(crate) fn absolute(path: &Path) -> io::Result<PathBuf> {
    let bytes = path.as_os_str().as_encoded_bytes();
    if bytes.is_empty() {
        return Err(io::const_error!(io::ErrorKind::InvalidInput, "cannot make an empty path absolute"));
    }
    let here;
    let (mut volume, mut all) = parts(bytes);
    if volume.is_empty() {
        here = env::current_dir()?;
        let (v, mut a) = parts(here.as_os_str().as_encoded_bytes());
        for p in all {
            if p.is_empty() {
                a.pop();
            } else {
                a.push(p);
            }
        }
        (volume, all) = (v, a);
    }
    let mut out = volume.to_vec();
    out.extend_from_slice(&all.join(&b'/'));
    // SAFETY: pieces of such strings, cut at ASCII characters.
    Ok(unsafe { crate::ffi::OsString::from_encoded_bytes_unchecked(out) }.into())
}
