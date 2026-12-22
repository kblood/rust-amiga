//! What must be given back at the end, however the program ends.
//!
//! AmigaOS does not clean up after a program: an open file stays locked and a window stays on the
//! screen until the next reset. Everything opened is therefore noted here.
use super::os::*;
use core::ffi::c_void;
use core::ptr::null_mut;

pub type Close = unsafe extern "C" fn(usize);

#[repr(C)]
struct Entry {
    next: *mut Entry,
    prev: *mut Entry,
    close: Close,
    value: usize,
}
static mut LAST: *mut Entry = null_mut();

/// Notes that `close(value)` is to be called at the end. Null if there is no memory.
#[unsafe(no_mangle)]
pub extern "C" fn amiga_own(close: Close, value: usize) -> *mut c_void {
    unsafe {
        let e = super::heap::alloc(size_of::<Entry>(), 4) as *mut Entry;
        if !e.is_null() {
            Forbid();
            e.write(Entry { next: LAST, prev: null_mut(), close, value });
            if !LAST.is_null() {
                (*LAST).prev = e;
            }
            LAST = e;
            Permit();
        }
        e as _
    }
}

/// Forgets a note, because the caller closes the thing itself.
///
/// # Safety
/// `e` comes from `amiga_own` and is used up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn amiga_disown(e: *mut c_void) {
    let e = e as *mut Entry;
    if e.is_null() {
        return;
    }
    Forbid();
    let (next, prev) = ((*e).next, (*e).prev);
    if !next.is_null() {
        (*next).prev = prev;
    }
    if prev.is_null() {
        LAST = next;
    } else {
        (*prev).next = next;
    }
    Permit();
    super::heap::free(e as *mut u8, size_of::<Entry>(), 4);
}

/// Closes what is left, the newest first.
pub(super) unsafe fn close_all() {
    while !LAST.is_null() {
        let (close, value) = ((*LAST).close, (*LAST).value);
        amiga_disown(LAST as _);
        close(value);
    }
}

unsafe extern "C" fn close_file(file: usize) {
    Close(file as Bptr);
}
unsafe extern "C" fn unlock(lock: usize) {
    UnLock(lock as Bptr);
}

/// An open file or a lock.
pub struct Handle {
    pub ptr: Bptr,
    note: *mut c_void,
    file: bool,
}
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Handle {
    /// The result of `Open`; the error code of dos.library if that failed.
    pub fn file(ptr: Bptr) -> Result<Handle, i32> {
        Self::new(ptr, true)
    }
    /// The result of `Lock`.
    pub fn lock(ptr: Bptr) -> Result<Handle, i32> {
        Self::new(ptr, false)
    }
    fn new(ptr: Bptr, file: bool) -> Result<Handle, i32> {
        if ptr == 0 {
            return Err(unsafe { IoErr() });
        }
        Ok(Handle { ptr, note: amiga_own(if file { close_file } else { unlock }, ptr as usize), file })
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            amiga_disown(self.note);
            if self.file {
                Close(self.ptr);
            } else {
                UnLock(self.ptr);
            }
        }
    }
}
