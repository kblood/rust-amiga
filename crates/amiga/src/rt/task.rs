//! Threads as processes of AmigaOS, and waiting for a value in memory to change.
use super::os::*;
use core::ffi::c_void;
use core::ptr::{addr_of_mut, null_mut};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, Ordering::*};

static MAIN: AtomicPtr<Process> = AtomicPtr::new(null_mut());
/// Threads that have not ended.
static RUNNING: AtomicU32 = AtomicU32::new(0);
/// Set when the program is to end; every thread then ends as soon as it would wait.
static QUIT: AtomicBool = AtomicBool::new(false);
static CODE: AtomicI32 = AtomicI32::new(0);

/// The running task, as `FindTask(0)` gives it. `ExecBase.ThisTask` is documented and saves the call.
#[inline(always)]
pub fn this() -> *mut Process {
    unsafe { *(exec().byte_add(276) as *const *mut Process) }
}

/// A number for the program, the same in all its tasks: the address of its process.
pub fn program_id() -> u32 {
    MAIN.load(Relaxed) as u32
}

static mut OLD_USER_DATA: *mut c_void = null_mut();

pub(super) unsafe fn init() {
    MAIN.store(this(), Relaxed);
    OLD_USER_DATA = (*this()).user_data;
    (*this()).user_data = null_mut();
}

pub fn is_main() -> bool {
    this() == MAIN.load(Relaxed)
}

#[repr(C)]
struct Waiter {
    next: *mut Waiter,
    address: usize,
    task: *mut Process,
    woken: bool,
}
static mut WAITERS: *mut Waiter = null_mut();
/// The signal exec keeps for short waits like this one; nothing to allocate.
const SINGLE: u32 = 1 << 4;

/// Waits until `wake` is called for this address, if it still holds `expected`. False if the time
/// ran out first.
pub fn wait(value: &AtomicU32, expected: u32, nanos: Option<u64>) -> bool {
    check_quit();
    unsafe {
        let timer = match nanos {
            Some(n) => match super::clock::Timer::start(n) {
                Some(t) => Some(t),
                None => return false,
            },
            None => None,
        };
        // `Wait` lets other tasks run although `Forbid` holds; both states come back after it.
        Forbid();
        if value.load(SeqCst) != expected {
            Permit();
            return true;
        }
        let mut w = Waiter { next: WAITERS, address: value.as_ptr() as usize, task: this(), woken: false };
        let w = addr_of_mut!(w);
        WAITERS = w;
        SetSignal(0, SINGLE);
        let signals = SINGLE | timer.as_ref().map_or(0, |t| t.signal());
        loop {
            Wait(signals);
            if (*w).woken || QUIT.load(Relaxed) || timer.as_ref().is_some_and(|t| t.done()) {
                break;
            }
        }
        let woken = (*w).woken;
        if !woken {
            let mut p = &raw mut WAITERS;
            while *p != w {
                p = &raw mut (**p).next;
            }
            *p = (*w).next;
        }
        Permit();
        drop(timer);
        check_quit();
        woken
    }
}

/// Wakes at most `most` waiting tasks and returns their number.
pub fn wake(value: *const AtomicU32, most: u32) -> u32 {
    let mut n = 0;
    unsafe {
        Forbid();
        // The list has the newest first, so go for the last one each time.
        while n < most {
            let mut p = &raw mut WAITERS;
            let mut last = null_mut();
            while !(*p).is_null() {
                if (**p).address == value as usize {
                    last = p;
                }
                p = &raw mut (**p).next;
            }
            if last.is_null() {
                break;
            }
            let w = *last;
            *last = (*w).next;
            (*w).woken = true;
            Signal((*w).task, SINGLE);
            n += 1;
        }
        Permit();
    }
    n
}

pub type Entry = unsafe extern "C" fn(*mut c_void);

#[repr(C)]
struct Start {
    message: Message,
    f: Entry,
    data: *mut c_void,
}

const NP_ENTRY: u32 = 0x8000_03eb;
const NP_INPUT: u32 = 0x8000_03ec;
const NP_OUTPUT: u32 = 0x8000_03ed;
const NP_CLOSE_INPUT: u32 = 0x8000_03ee;
const NP_CLOSE_OUTPUT: u32 = 0x8000_03ef;
const NP_STACK_SIZE: u32 = 0x8000_03f3;
const NP_NAME: u32 = 0x8000_03f4;

/// Starts a process that calls `f(data)`. False if AmigaOS has no room for it.
///
/// # Safety
/// `f` must be fine with running beside everything else.
pub unsafe fn spawn(stack: usize, f: Entry, data: *mut c_void) -> bool {
    super::MANY_TASKS.store(true, SeqCst);
    let start = super::heap::alloc_zeroed(size_of::<Start>(), 4) as *mut Start;
    if start.is_null() {
        return false;
    }
    (*start).message.length = size_of::<Start>() as u16;
    (*start).f = f;
    (*start).data = data;
    let tag = |tag, data| Tag { tag, data };
    let tags = [
        tag(NP_ENTRY, entry as extern "C" fn() -> i32 as usize as u32),
        tag(NP_STACK_SIZE, stack.max(8192).next_multiple_of(16) as u32),
        tag(NP_NAME, c"Rust thread".as_ptr() as u32),
        tag(NP_INPUT, super::console::input_if_any() as u32),
        tag(NP_OUTPUT, super::console::output_if_any() as u32),
        tag(NP_CLOSE_INPUT, 0),
        tag(NP_CLOSE_OUTPUT, 0),
        TAG_END,
    ];
    RUNNING.fetch_add(1, SeqCst);
    let p = CreateNewProc(tags.as_ptr());
    if p.is_null() {
        RUNNING.fetch_sub(1, SeqCst);
        super::heap::free(start as _, size_of::<Start>(), 4);
        return false;
    }
    PutMsg(addr_of_mut!((*p).msg_port), start as _);
    true
}

extern "C" fn entry() -> i32 {
    unsafe {
        let port = addr_of_mut!((*this()).msg_port);
        WaitPort(port);
        let start = GetMsg(port) as *mut Start;
        let (f, data) = ((*start).f, (*start).data);
        super::heap::free(start as _, size_of::<Start>(), 4);
        (*this()).user_data = null_mut();
        let locals = locals();
        if !locals.is_null() {
            amiga_call_thread(f, data, locals);
        }
        free_locals();
        // From here to the end of the process no other task runs, so the program cannot be
        // unloaded under it.
        Forbid();
        RUNNING.fetch_sub(1, SeqCst);
        wake(&RUNNING, u32::MAX);
        0
    }
}

unsafe extern "C" {
    /// Calls `f(data)` and keeps the stack pointer in `*sp`; `amiga_leave_thread(*sp)` ends that
    /// call from anywhere below it. Both are in `amiga-ld`.
    fn amiga_call_thread(f: Entry, data: *mut c_void, sp: *mut *mut u8);
    fn amiga_leave_thread(sp: *mut u8) -> !;
}

/// Ends the running thread, or the whole program if it is the first one.
fn end_this() -> ! {
    if is_main() {
        super::start::leave(CODE.load(Relaxed))
    }
    unsafe { amiga_leave_thread(*locals()) }
}

fn check_quit() {
    if QUIT.load(Relaxed) && !(is_main() && ENDING.load(Relaxed)) {
        end_this()
    }
}
/// Set while the first task waits for the others.
static ENDING: AtomicBool = AtomicBool::new(false);

/// Ends the program with this code, from any thread. Other threads end when they next wait for
/// something, and the program only after them.
pub fn exit(code: i32) -> ! {
    unsafe { Forbid() };
    if !QUIT.swap(true, SeqCst) {
        CODE.store(code, SeqCst);
    }
    unsafe {
        let mut w = WAITERS;
        while !w.is_null() {
            Signal((*w).task, SINGLE);
            w = (*w).next;
        }
        Permit();
    }
    end_this()
}

/// Waits for all threads, on the way out of the first one. Gives the code to end with.
pub(super) fn finish(code: i32) -> i32 {
    unsafe {
        Forbid();
        if !QUIT.swap(true, SeqCst) {
            CODE.store(code, SeqCst);
        }
        ENDING.store(true, SeqCst);
        let mut w = WAITERS;
        while !w.is_null() {
            Signal((*w).task, SINGLE);
            w = (*w).next;
        }
        loop {
            // Threads that now would wait see `QUIT` and end; `ENDING` holds only for this task.
            let n = RUNNING.load(SeqCst);
            if n == 0 {
                break;
            }
            let mut w = Waiter { next: WAITERS, address: RUNNING.as_ptr() as usize, task: this(), woken: false };
            let w = addr_of_mut!(w);
            WAITERS = w;
            while !(*w).woken {
                Wait(SINGLE);
            }
        }
        Permit();
        free_locals();
        (*this()).user_data = OLD_USER_DATA;
    }
    CODE.load(SeqCst)
}

/// Thread-local values: a table of pointers in `tc_UserData`, made when first needed. The first
/// entry belongs to this module.
pub const LOCALS: usize = 256;

pub fn locals() -> *mut *mut u8 {
    unsafe {
        let t = this();
        let mut p = (*t).user_data as *mut *mut u8;
        if p.is_null() {
            p = super::heap::alloc_zeroed(LOCALS * 4, 4) as _;
            (*t).user_data = p as _;
        }
        p
    }
}

unsafe fn free_locals() {
    let t = this();
    if !(*t).user_data.is_null() {
        super::heap::free((*t).user_data as _, LOCALS * 4, 4);
        (*t).user_data = null_mut();
    }
}

library! { [exec()]
    fn SetTaskPri(task: *mut Process = "a1", priority: i32 = "d0") -> i32 = -300;
}

/// Lets another task of the same priority run.
pub fn yield_now() {
    check_quit();
    unsafe { SetTaskPri(this(), (*this()).node.pri as i32) };
}

/// Lets other tasks run for this time, or longer but never less, also if a signal or an inexact timer ends the waiting early.
pub fn sleep(nanos: u64) {
    let never = AtomicU32::new(0);
    let start = super::clock::nanos();
    let mut left = nanos;
    while left > 0 {
        wait(&never, 0, Some(left));
        left = nanos.saturating_sub(super::clock::nanos() - start);
    }
}
