use crate::ffi::{OsStr, OsString};
use crate::path::{Path, PathBuf};
use crate::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use crate::sys::pal::rt::os;
use crate::sys::pal::{from_latin1, last_error};
use crate::{env, fmt, io, iter, slice};

/// The full name of a lock.
pub(crate) fn name_of(lock: os::Bptr) -> io::Result<PathBuf> {
    let mut buffer = vec![0u8; 256];
    loop {
        if unsafe { os::NameFromLock(lock, buffer.as_mut_ptr(), buffer.len() as i32) } != 0 {
            let n = buffer.iter().position(|c| *c == 0).unwrap_or(0);
            return Ok(from_latin1(&buffer[..n]).into());
        }
        let e = last_error();
        // ERROR_LINE_TOO_LONG
        if e.raw_os_error() != Some(120) || buffer.len() > 1 << 16 {
            return Err(e);
        }
        buffer = vec![0u8; buffer.len() * 4];
    }
}

pub fn getcwd() -> io::Result<PathBuf> {
    unsafe {
        let here = os::CurrentDir(0);
        os::CurrentDir(here);
        name_of(here)
    }
}

/// The lock the shell gave us, to be put back at the end.
static FIRST: AtomicI32 = AtomicI32::new(0);
static CHANGED: AtomicBool = AtomicBool::new(false);

/// Holds for the running thread and for those it starts.
pub fn chdir(path: &Path) -> io::Result<()> {
    use crate::sys::pal::rt::{own, task};
    let name = crate::sys::path::native(path)?;
    let lock = unsafe { os::Lock(name.as_ptr(), os::SHARED_LOCK) };
    if lock == 0 {
        return Err(last_error());
    }
    let mut info = os::FileInfo::EMPTY;
    if unsafe { os::Examine(lock, &mut info) } == 0 || !info.is_dir() {
        unsafe { os::UnLock(lock) };
        return Err(io::ErrorKind::NotADirectory.into());
    }
    unsafe extern "C" fn back(_: usize) {
        unsafe { os::UnLock(os::CurrentDir(FIRST.load(Ordering::Relaxed))) }
    }
    let old = unsafe { os::CurrentDir(lock) };
    if task::is_main() && !CHANGED.swap(true, Ordering::Relaxed) {
        FIRST.store(old, Ordering::Relaxed);
        own::amiga_own(back, 0);
    } else if task::is_main() {
        unsafe { os::UnLock(old) };
    }
    // The first directory of another thread belongs to its process, which frees it.
    Ok(())
}

/// AmigaOS has no such lists in variables; `;` cannot stand in for `:`, which names volumes.
const SEPARATOR: u8 = b';';

fn is_separator(b: &u8) -> bool {
    *b == SEPARATOR
}
fn to_path(part: &[u8]) -> &Path {
    // SAFETY: cut from an OsStr at an ASCII character.
    Path::new(unsafe { OsStr::from_encoded_bytes_unchecked(part) })
}
fn to_path_buf(part: &[u8]) -> PathBuf {
    to_path(part).to_path_buf()
}

pub type SplitPaths<'a> = iter::Map<slice::Split<'a, u8, fn(&u8) -> bool>, fn(&[u8]) -> PathBuf>;
pub type SplitPathsRef<'a> = iter::Map<slice::Split<'a, u8, fn(&u8) -> bool>, fn(&[u8]) -> &Path>;

pub fn split_paths(unparsed: &OsStr) -> SplitPaths<'_> {
    unparsed.as_encoded_bytes().split(is_separator as fn(&u8) -> bool).map(to_path_buf as fn(&[u8]) -> PathBuf)
}
pub fn split_paths_ref(unparsed: &OsStr) -> Option<SplitPathsRef<'_>> {
    Some(unparsed.as_encoded_bytes().split(is_separator as fn(&u8) -> bool).map(to_path as fn(&[u8]) -> &Path))
}

#[derive(Debug)]
pub struct JoinPathsError;

pub fn join_paths<I, T>(paths: I) -> Result<OsString, JoinPathsError>
where
    I: Iterator<Item = T>,
    T: AsRef<OsStr>,
{
    let mut out = OsString::new();
    for (i, path) in paths.enumerate() {
        let path = path.as_ref();
        if path.as_encoded_bytes().contains(&SEPARATOR) {
            return Err(JoinPathsError);
        }
        if i > 0 {
            out.push(";");
        }
        out.push(path);
    }
    Ok(out)
}

impl fmt::Display for JoinPathsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("path segment contains separator `;`")
    }
}
impl crate::error::Error for JoinPathsError {}

/// `PROGDIR:` is the directory the program was loaded from.
pub fn current_exe() -> io::Result<PathBuf> {
    let name = env::args_os().next().ok_or(io::Error::UNSUPPORTED_PLATFORM)?;
    let name = Path::new(&name).file_name().map(OsStr::to_os_string).unwrap_or(name);
    let mut full = OsString::from("PROGDIR:");
    full.push(name.to_str().and_then(|n| n.rsplit(':').next()).unwrap_or(""));
    Ok(full.into())
}

pub fn temp_dir() -> PathBuf {
    PathBuf::from("T:")
}

pub fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}
