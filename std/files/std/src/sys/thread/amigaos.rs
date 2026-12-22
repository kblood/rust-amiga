use crate::ffi::c_void;
use crate::io;
use crate::num::NonZero;
use crate::sync::Arc;
use crate::sync::atomic::{AtomicU32, Ordering};
use crate::sys::pal::rt::task;
use crate::thread::ThreadInit;
use crate::time::Duration;

/// A process of AmigaOS. They share the one processor, each for a short time.
pub struct Thread {
    ended: Arc<AtomicU32>,
}

pub const DEFAULT_MIN_STACK_SIZE: usize = 256 * 1024;

struct Start {
    init: Box<ThreadInit>,
    ended: Arc<AtomicU32>,
}

/// Dropped when the thread has run to its end.
struct Ended(Arc<AtomicU32>);
impl Drop for Ended {
    fn drop(&mut self) {
        self.0.store(1, Ordering::Release);
        task::wake(&*self.0, u32::MAX);
    }
}

unsafe extern "C" fn run(data: *mut c_void) {
    // SAFETY: `new` has made it for this thread alone.
    let start = unsafe { Box::from_raw(data as *mut Start) };
    let Start { init, ended } = *start;
    let ended = Ended(ended);
    #[inline(never)]
    fn body(init: Box<ThreadInit>) {
        let main = init.init();
        main();
    }
    body(init);
    // SAFETY: the last use of thread-local values.
    unsafe { crate::sys::thread_local::key::destroy_tls() };
    drop(ended);
}

impl Thread {
    // unsafe: see thread::Builder::spawn_unchecked for safety requirements
    pub unsafe fn new(stack: usize, init: Box<ThreadInit>) -> io::Result<Thread> {
        let ended = Arc::new(AtomicU32::new(0));
        let start = Box::into_raw(Box::new(Start { init, ended: ended.clone() }));
        if unsafe { task::spawn(stack, run, start.cast()) } {
            Ok(Thread { ended })
        } else {
            drop(unsafe { Box::from_raw(start) });
            Err(io::ErrorKind::OutOfMemory.into())
        }
    }

    pub fn join(self) {
        while self.ended.load(Ordering::Acquire) == 0 {
            task::wait(&self.ended, 0, None);
        }
    }
}

pub fn available_parallelism() -> io::Result<NonZero<usize>> {
    Ok(NonZero::<usize>::MIN)
}

pub fn yield_now() {
    task::yield_now()
}

pub fn sleep(dur: Duration) {
    task::sleep(dur.as_nanos().try_into().unwrap_or(u64::MAX))
}
