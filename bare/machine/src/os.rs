//! exec.library and graphics.library, as far as they are needed. Names, offsets, registers and structures are those of the public
//! AmigaOS documentation.
#![allow(non_snake_case)]
use core::ffi::{CStr, c_void};
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicPtr, Ordering::Relaxed};

/// Functions of a library: every argument in a register, the base in A6. `ir2c` makes a `jsr` of the name after `asm:`.
macro_rules! calls {
    ($base:expr; $($name:ident($($a:ident: $t:ty = $r:literal),*) $(-> $ret:ty)? = $off:literal;)*) => {$(
        #[inline(always)]
        pub unsafe fn $name($($a: $t),*) $(-> $ret)? {
            unsafe extern "C" {
                #[link_name = concat!("asm:jsr ", $off, "(%a6)|d0|", $($r, ",",)* "a6|d0,d1,a0,a1")]
                fn call($($a: $t,)* base: *mut c_void) $(-> $ret)?;
            }
            unsafe { call($($a,)* $base) }
        }
    )*};
}

/// Its base stands at address 4.
#[inline(always)]
pub fn exec() -> *mut c_void {
    unsafe { *core::hint::black_box(4 as *const *mut c_void) }
}

static GRAPHICS: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

calls! { exec();
    Disable() = -120;
    Enable() = -126;
    AddIntServer(number: u32 = "d0", server: *mut Server = "a1") = -168;
    AllocMem(size: u32 = "d0", kind: u32 = "d1") -> *mut u8 = -198;
    AllocAbs(size: u32 = "d0", place: *mut u8 = "a1") -> *mut u8 = -204;
    AvailMem(kind: u32 = "d1") -> u32 = -216;
    FindTask(name: *const u8 = "a1") -> *mut c_void = -294;
    AllocSignal(number: i32 = "d0") -> i32 = -330;
    OpenDevice(name: *const u8 = "a0", unit: u32 = "d0", request: *mut Request = "a1", flags: u32 = "d1") -> i32 = -444;
    DoIO(request: *mut Request = "a1") -> i32 = -456;
    SendIO(request: *mut Request = "a1") = -462;
    CheckIO(request: *mut Request = "a1") -> *mut c_void = -468;
    WaitIO(request: *mut Request = "a1") -> i32 = -474;
    OpenLibrary(name: *const u8 = "a1", version: u32 = "d0") -> *mut c_void = -552;
}

calls! { GRAPHICS.load(Relaxed);
    LoadView(view: *const c_void = "a1") = -222;
    WaitTOF() = -270;
    OwnBlitter() = -456;
    DisownBlitter() = -462;
}

// dos.library, for a game that was started from a hard disk. Only the `hdf` build has it.
#[cfg(feature = "hdf")]
static DOS: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

#[cfg(feature = "hdf")]
calls! { DOS.load(Relaxed);
    Open(name: *const u8 = "d1", mode: i32 = "d2") -> u32 = -30;
    Read(file: u32 = "d1", to: *mut u8 = "d2", length: i32 = "d3") -> i32 = -42;
    Write(file: u32 = "d1", from: *mut u8 = "d2", length: i32 = "d3") -> i32 = -48;
    Seek(file: u32 = "d1", at: i32 = "d2", mode: i32 = "d3") -> i32 = -66;
    IoErr() -> i32 = -132;
}

/// `MODE_OLDFILE` and `OFFSET_BEGINNING` of dos.library.
#[cfg(feature = "hdf")]
pub const MODE_OLD: i32 = 1005;
#[cfg(feature = "hdf")]
pub const BEGINNING: i32 = -1;

/// Opens dos.library. Returns whether it is open. There is none yet while a boot block runs. From here on nobody asks the player in a
/// window that the game hides to put a disk in: the call fails instead.
///
/// # Safety
/// Only in a process, that is, a task that AmigaDOS has started.
#[cfg(feature = "hdf")]
pub(crate) unsafe fn open_dos() -> bool {
    const WINDOW: usize = 184; // pr_WindowPtr
    unsafe { FindTask(null()).cast::<u8>().add(WINDOW).cast::<i32>().write(-1) }
    let base = unsafe { OpenLibrary(c"dos.library".as_ptr().cast(), 33) };
    DOS.store(base, Relaxed);
    !base.is_null()
}

pub const CHIP: u32 = 2;
pub const LARGEST: u32 = 0x20000;

#[repr(C)]
pub struct Node {
    pub next: *mut Node,
    pub last: *mut Node,
    pub kind: u8,
    pub priority: i8,
    pub name: *const u8,
}

#[repr(C)]
pub struct Port {
    node: Node,
    flags: u8,
    signal: u8,
    task: *mut c_void,
    head: *mut Node,
    tail: *mut Node,
    before: *mut Node,
    list_kind: u8,
    pad: u8,
}

/// Also what the system gives to an interrupt server and to an input handler.
#[repr(C)]
pub struct Server {
    pub node: Node,
    pub data: *mut c_void,
    pub code: unsafe extern "C" fn(),
}

/// A standard request to a device.
#[repr(C)]
pub struct Request {
    node: Node,
    port: *mut Port,
    size: u16,
    device: *mut c_void,
    unit: *mut c_void,
    pub command: u16,
    pub flags: u8,
    pub error: i8,
    pub actual: u32,
    pub length: u32,
    pub data: *mut c_void,
    pub offset: u32,
}

const EMPTY: Node = Node { next: null_mut(), last: null_mut(), kind: 0, priority: 0, name: null() };
impl Node {
    /// 2: an interrupt, 4: a port, 5: a message.
    pub const fn new(kind: u8, priority: i8, name: &'static CStr) -> Node {
        Node { kind, priority, name: name.as_ptr().cast(), ..EMPTY }
    }
}
impl Port {
    pub const fn new() -> Port {
        Port {
            node: Node { kind: 4, ..EMPTY },
            flags: 0,
            signal: 0,
            task: null_mut(),
            head: null_mut(),
            tail: null_mut(),
            before: null_mut(),
            list_kind: 5,
            pad: 0,
        }
    }
}
impl Default for Port {
    fn default() -> Self {
        Port::new()
    }
}
impl Request {
    pub const fn new() -> Request {
        Request {
            node: Node { kind: 5, ..EMPTY },
            port: null_mut(),
            size: size_of::<Request>() as u16,
            device: null_mut(),
            unit: null_mut(),
            command: 0,
            flags: 0,
            error: 0,
            actual: 0,
            length: 0,
            data: null_mut(),
            offset: 0,
        }
    }
    /// Opens a device; this task gets the answers. CreateIORequest and its like came with version 36.
    ///
    /// # Safety
    /// Both must stay where they are for ever.
    pub unsafe fn open(this: *mut Request, port: *mut Port, device: &'static CStr) -> bool {
        unsafe { Request::open_unit(this, port, device, 0) }
    }
    /// The same for unit `unit` of the device, for example drive 1 of trackdisk.device.
    ///
    /// # Safety
    /// As for `open`; `port` is the port of this request alone.
    pub unsafe fn open_unit(this: *mut Request, port: *mut Port, device: &'static CStr, unit: u32) -> bool {
        unsafe {
            (*port).signal = AllocSignal(-1) as u8;
            (*port).task = FindTask(null());
            (*port).head = (&raw mut (*port).tail).cast();
            (*port).before = (&raw mut (*port).head).cast();
            (*this).port = port;
            OpenDevice(device.as_ptr().cast(), unit, this, 0) == 0
        }
    }
}
impl Default for Request {
    fn default() -> Self {
        Request::new()
    }
}

pub(crate) unsafe fn open_graphics() {
    unsafe { GRAPHICS.store(OpenLibrary(c"graphics.library".as_ptr().cast(), 0), Relaxed) }
}

const _: () = {
    // Sizes as the system has them: words on even addresses, longs too.
    #[cfg(target_arch = "m68k")]
    assert!(size_of::<Node>() == 14 && size_of::<Port>() == 34 && size_of::<Server>() == 22 && size_of::<Request>() == 48);
};
