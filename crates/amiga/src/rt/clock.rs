//! Time from timer.device.
use super::os::*;
use core::ffi::c_void;
use core::ptr::null_mut;

/// `struct timerequest`.
#[repr(C)]
pub struct TimeRequest {
    pub message: Message,
    pub device: *mut c_void,
    pub unit: *mut c_void,
    pub command: u16,
    pub flags: u8,
    pub error: i8,
    pub seconds: u32,
    pub micros: u32,
}
const _: () = assert!(size_of::<TimeRequest>() == 40);

pub const UNIT_MICROHZ: u32 = 0;
pub const TR_ADDREQUEST: u16 = 9;

pub static TIMER: Base = Base::new();
static mut REQUEST: *mut TimeRequest = null_mut();

library! { [TIMER.get()]
    fn ReadEClock(value: *mut [u32; 2] = "a0") -> u32 = -60;
    fn GetSysTime(value: *mut [u32; 2] = "a0") = -66;
}

pub(super) fn open() -> bool {
    if !TIMER.get().is_null() {
        return true;
    }
    unsafe {
        let r = super::heap::alloc_zeroed(size_of::<TimeRequest>(), 8) as *mut TimeRequest;
        if r.is_null() || OpenDevice(c"timer.device".as_ptr(), UNIT_MICROHZ, r as _, 0) != 0 {
            return false;
        }
        REQUEST = r;
        TIMER.set((*r).device);
    }
    true
}

pub(super) unsafe fn close() {
    if !TIMER.get().is_null() {
        TIMER.set(null_mut());
        CloseDevice(REQUEST as _);
    }
}

/// A counter that only goes forward, and how often it counts in a second (about 700 000).
pub fn eclock() -> (u64, u32) {
    if !open() {
        return (0, 1);
    }
    let mut v = [0; 2];
    let f = unsafe { ReadEClock(&mut v) };
    ((v[0] as u64) << 32 | v[1] as u64, f)
}

/// Nanoseconds since some moment in the past.
pub fn nanos() -> u64 {
    let (n, f) = eclock();
    let f = f as u64;
    n / f * 1_000_000_000 + n % f * 1_000_000_000 / f
}

/// Seconds and microseconds since 1 January 1978, in the local time AmigaOS keeps.
pub fn system_time() -> (u32, u32) {
    let mut v = [0; 2];
    if open() {
        unsafe { GetSysTime(&mut v) };
    }
    (v[0], v[1])
}

/// From 1 January 1970 to 1 January 1978.
pub const UNIX_SECONDS: u64 = 252_460_800;

/// A request to timer.device that signals the running task after some time.
pub struct Timer {
    port: *mut MsgPort,
    request: *mut TimeRequest,
}
impl Timer {
    pub fn start(nanos: u64) -> Option<Timer> {
        unsafe {
            if !open() {
                return None;
            }
            let port = CreateMsgPort();
            let r = CreateIORequest(port, size_of::<TimeRequest>() as u32) as *mut TimeRequest;
            if r.is_null() {
                if !port.is_null() {
                    DeleteMsgPort(port);
                }
                return None;
            }
            let micros = nanos.div_ceil(1000);
            (*r).device = (*REQUEST).device;
            (*r).unit = (*REQUEST).unit;
            (*r).command = TR_ADDREQUEST;
            (*r).seconds = (micros / 1_000_000).min(i32::MAX as u64) as u32;
            (*r).micros = (micros % 1_000_000) as u32;
            SendIO(r as _);
            Some(Timer { port, request: r })
        }
    }
    pub fn signal(&self) -> u32 {
        1 << unsafe { (*self.port).sig_bit }
    }
    pub fn done(&self) -> bool {
        unsafe { !CheckIO(self.request as _).is_null() }
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        unsafe {
            if !self.done() {
                AbortIO(self.request as _);
            }
            WaitIO(self.request as _);
            DeleteIORequest(self.request as _);
            DeleteMsgPort(self.port);
        }
    }
}
