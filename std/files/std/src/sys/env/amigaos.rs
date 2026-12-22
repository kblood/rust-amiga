pub use super::common::Env;
use crate::collections::BTreeMap;
use crate::ffi::{CStr, CString, OsStr, OsString};
use crate::sync::{Mutex, MutexGuard, PoisonError};
use crate::sys::pal::rt::{os, task};
use crate::sys::pal::{from_latin1, to_latin1, unsupported};
use crate::{fs, io};

/// Changes stay inside the program. AmigaOS keeps shell variables with a process, so threads
/// would not see them otherwise. Names are the same in upper and lower case.
static CHANGED: Mutex<BTreeMap<OsString, Option<OsString>>> = Mutex::new(BTreeMap::new());

fn changed() -> MutexGuard<'static, BTreeMap<OsString, Option<OsString>>> {
    CHANGED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn system(name: &OsStr) -> Option<OsString> {
    let name = CString::new(to_latin1(name.as_encoded_bytes())).ok()?;
    let mut buffer = vec![0u8; 256];
    loop {
        // SAFETY: the buffer is as long as said.
        let n = unsafe { os::GetVar(name.as_ptr(), buffer.as_mut_ptr(), buffer.len() as i32, 0) };
        let n = usize::try_from(n).ok()?;
        if n + 1 < buffer.len() {
            return Some(from_latin1(&buffer[..n]));
        }
        // Cut off: IoErr tells the true length.
        let all = unsafe { os::IoErr() }.max(n as i32) as usize;
        if all + 2 <= buffer.len() || all > 1 << 20 {
            return Some(from_latin1(&buffer[..n]));
        }
        buffer.resize(all + 2, 0);
    }
}

pub fn getenv(name: &OsStr) -> Option<OsString> {
    match changed().get(&name.to_ascii_uppercase()) {
        Some(v) => v.clone(),
        None => system(name),
    }
}

/// The variables of the shell, those in `ENV:` and the changes of this program.
pub fn env() -> Env {
    let mut names = Vec::new();
    // SAFETY: the list belongs to this process; variables are `LocalVar`s of type 0.
    unsafe {
        let mut n = (*task::this()).local_vars.head;
        while !n.is_null() && !(*n).succ.is_null() {
            if (*n).kind == 0 {
                names.push(from_latin1(CStr::from_ptr((*n).name).to_bytes()));
            }
            n = (*n).succ;
        }
    }
    for e in fs::read_dir("ENV:").into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_file()) {
            names.push(e.file_name());
        }
    }
    let mut all = BTreeMap::new();
    for n in names {
        if let Some(v) = system(&n) {
            all.entry(n.to_ascii_uppercase()).or_insert((n, v));
        }
    }
    for (n, v) in changed().iter() {
        match v {
            Some(v) => drop(all.insert(n.clone(), (n.clone(), v.clone()))),
            None => drop(all.remove(n)),
        }
    }
    Env::new(all.into_values().collect())
}

pub unsafe fn setenv(name: &OsStr, value: &OsStr) -> io::Result<()> {
    if name.is_empty() {
        return unsupported();
    }
    changed().insert(name.to_ascii_uppercase(), Some(value.to_os_string()));
    Ok(())
}

pub unsafe fn unsetenv(name: &OsStr) -> io::Result<()> {
    changed().insert(name.to_ascii_uppercase(), None);
    Ok(())
}
