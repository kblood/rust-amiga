//! Keys are places in a table each task has in its `tc_UserData`.
use crate::cell::UnsafeCell;
use crate::ptr::null_mut;
use crate::sync::atomic::{AtomicUsize, Ordering};
use crate::sys::pal::rt::task::{LOCALS, locals};

pub type Key = usize;
type Dtor = unsafe extern "C" fn(*mut u8);

/// The first place is not ours.
static NEXT: AtomicUsize = AtomicUsize::new(1);

struct Dtors(UnsafeCell<[Option<Dtor>; LOCALS]>);
// SAFETY: every place is written once, before its key is given out.
unsafe impl Sync for Dtors {}
static DTORS: Dtors = Dtors(UnsafeCell::new([None; LOCALS]));

pub fn create(dtor: Option<Dtor>) -> Key {
    let key = NEXT.fetch_add(1, Ordering::Relaxed);
    if key >= LOCALS {
        rtabort!("more than {} thread-local variables", LOCALS - 1);
    }
    unsafe { (*DTORS.0.get())[key] = dtor };
    key
}

fn place(key: Key) -> *mut *mut u8 {
    let table = locals();
    if table.is_null() {
        rtabort!("no memory for thread-local variables");
    }
    unsafe { table.add(key) }
}

#[inline]
pub unsafe fn set(key: Key, value: *mut u8) {
    unsafe { *place(key) = value }
}

#[inline]
pub unsafe fn get(key: Key) -> *mut u8 {
    unsafe { *place(key) }
}

pub unsafe fn destroy(_key: Key) {}

/// Drops the values of the running thread. Doing so may make new ones, hence the rounds.
#[inline(never)]
pub unsafe fn destroy_tls() {
    for _ in 0..5 {
        let mut any = false;
        for key in 1..NEXT.load(Ordering::Relaxed).min(LOCALS) {
            unsafe {
                let value = get(key);
                if let Some(dtor) = (*DTORS.0.get())[key]
                    && !value.is_null()
                {
                    set(key, null_mut());
                    dtor(value);
                    any = true;
                }
            }
        }
        if !any {
            break;
        }
    }
    crate::rt::thread_cleanup();
}
