//! Calls to exec.library and dos.library, and the few structures the runtime needs.
//!
//! Names, offsets and registers are those of the public AmigaOS documentation (autodocs).
//! `tools/check-lvo.py` compares them with a function table.
#![allow(non_snake_case, clippy::too_many_arguments, clashing_extern_declarations)]
use core::ffi::{c_char, c_void};

/// Declares functions of an Amiga library.
///
/// ```ignore
/// library! { [base_expression]
///     pub fn AllocMem(size: u32 = "d0", flags: u32 = "d1") -> *mut u8 = -198;
/// }
/// ```
///
/// Every argument is one register wide. The link name is a message to `ir2c`, which makes the
/// `jsr` out of it; D0, D1, A0, A1, FP0 and FP1 are lost, as AmigaOS demands.
#[macro_export]
macro_rules! library {
    ([$base:expr] $($(#[$m:meta])* $v:vis fn $name:ident($($a:ident: $t:ty = $r:literal),* $(,)?) $(-> $ret:ty)? = $off:literal;)*) => {$(
        $(#[$m])*
        #[inline(always)]
        #[allow(non_snake_case, clippy::too_many_arguments, clippy::missing_safety_doc)]
        $v unsafe fn $name($($a: $t),*) $(-> $ret)? {
            unsafe extern "C" {
                #[link_name = concat!("asm:jsr ", $off, "(%a6)|d0|", $($r, ",",)* "a6|d0,d1,a0,a1,fp0,fp1")]
                fn call($($a: $t,)* base: *mut ::core::ffi::c_void) $(-> $ret)?;
            }
            unsafe { call($($a,)* $base) }
        }
    )*};
}
#[allow(unused_imports)]
pub(crate) use library;

/// A pointer in units of four bytes, as dos.library uses it.
pub type Bptr = i32;
pub type Str = *const c_char;

/// exec.library's base always stands at address 4.
#[inline(always)]
pub fn exec() -> *mut c_void {
    unsafe { *core::hint::black_box(4 as *const *mut c_void) }
}

unsafe extern "C" {
    /// In `start.rs`, or in `std`.
    #[link_name = "amiga_dos_base"]
    pub safe static DOS: Base;
}

/// Base address of an open library. Written once at the start.
#[repr(transparent)]
pub struct Base(core::sync::atomic::AtomicPtr<c_void>);
impl Base {
    pub const fn new() -> Self {
        Base(core::sync::atomic::AtomicPtr::new(core::ptr::null_mut()))
    }
    #[inline(always)]
    pub fn get(&self) -> *mut c_void {
        self.0.load(core::sync::atomic::Ordering::Relaxed)
    }
    pub fn set(&self, p: *mut c_void) {
        self.0.store(p, core::sync::atomic::Ordering::Relaxed)
    }
}

pub const MEMF_PUBLIC: u32 = 1;
pub const MEMF_CHIP: u32 = 2;
pub const MEMF_FAST: u32 = 4;
pub const MEMF_CLEAR: u32 = 0x10000;
pub const MEMF_LARGEST: u32 = 0x20000;
pub const SIGBREAKF_CTRL_C: u32 = 1 << 12;

library! { [exec()]
    pub fn Forbid() = -132;
    pub fn Permit() = -138;
    pub fn AllocMem(size: u32 = "d0", flags: u32 = "d1") -> *mut u8 = -198;
    pub fn FreeMem(memory: *mut u8 = "a1", size: u32 = "d0") = -210;
    pub fn AvailMem(flags: u32 = "d1") -> u32 = -216;
    pub fn FindTask(name: Str = "a1") -> *mut Process = -294;
    pub fn SetSignal(new: u32 = "d0", mask: u32 = "d1") -> u32 = -306;
    pub fn Wait(signals: u32 = "d0") -> u32 = -318;
    pub fn Signal(task: *mut Process = "a1", signals: u32 = "d0") = -324;
    pub fn AllocSignal(number: i32 = "d0") -> i32 = -330;
    pub fn FreeSignal(number: i32 = "d0") = -336;
    pub fn PutMsg(port: *mut MsgPort = "a0", message: *mut Message = "a1") = -366;
    pub fn GetMsg(port: *mut MsgPort = "a0") -> *mut Message = -372;
    pub fn ReplyMsg(message: *mut Message = "a1") = -378;
    pub fn WaitPort(port: *mut MsgPort = "a0") -> *mut Message = -384;
    pub fn CloseLibrary(library: *mut c_void = "a1") = -414;
    pub fn OpenDevice(name: Str = "a0", unit: u32 = "d0", request: *mut c_void = "a1", flags: u32 = "d1") -> i32 = -444;
    pub fn CloseDevice(request: *mut c_void = "a1") = -450;
    pub fn DoIO(request: *mut c_void = "a1") -> i32 = -456;
    pub fn SendIO(request: *mut c_void = "a1") = -462;
    pub fn CheckIO(request: *mut c_void = "a1") -> *mut c_void = -468;
    pub fn WaitIO(request: *mut c_void = "a1") -> i32 = -474;
    pub fn AbortIO(request: *mut c_void = "a1") = -480;
    pub fn OpenLibrary(name: Str = "a1", version: u32 = "d0") -> *mut c_void = -552;
    pub fn CacheClearU() = -636;
    pub fn CreateIORequest(port: *mut MsgPort = "a0", size: u32 = "d0") -> *mut c_void = -654;
    pub fn DeleteIORequest(request: *mut c_void = "a0") = -660;
    pub fn CreateMsgPort() -> *mut MsgPort = -666;
    pub fn DeleteMsgPort(port: *mut MsgPort = "a0") = -672;
}

library! { [DOS.get()]
    pub fn Open(name: Str = "d1", mode: i32 = "d2") -> Bptr = -30;
    pub fn Close(file: Bptr = "d1") -> i32 = -36;
    pub fn Read(file: Bptr = "d1", buffer: *mut u8 = "d2", length: i32 = "d3") -> i32 = -42;
    pub fn Write(file: Bptr = "d1", buffer: *const u8 = "d2", length: i32 = "d3") -> i32 = -48;
    pub fn Input() -> Bptr = -54;
    pub fn Output() -> Bptr = -60;
    pub fn Seek(file: Bptr = "d1", position: i32 = "d2", mode: i32 = "d3") -> i32 = -66;
    pub fn DeleteFile(name: Str = "d1") -> i32 = -72;
    pub fn Rename(old: Str = "d1", new: Str = "d2") -> i32 = -78;
    pub fn Lock(name: Str = "d1", mode: i32 = "d2") -> Bptr = -84;
    pub fn UnLock(lock: Bptr = "d1") = -90;
    pub fn DupLock(lock: Bptr = "d1") -> Bptr = -96;
    pub fn Examine(lock: Bptr = "d1", info: *mut FileInfo = "d2") -> i32 = -102;
    pub fn ExNext(lock: Bptr = "d1", info: *mut FileInfo = "d2") -> i32 = -108;
    pub fn CreateDir(name: Str = "d1") -> Bptr = -120;
    pub fn CurrentDir(lock: Bptr = "d1") -> Bptr = -126;
    pub fn IoErr() -> i32 = -132;
    pub fn SetProtection(name: Str = "d1", bits: u32 = "d2") -> i32 = -186;
    pub fn DateStamp(date: *mut Date = "d1") -> *mut Date = -192;
    pub fn Delay(ticks: i32 = "d1") = -198;
    pub fn IsInteractive(file: Bptr = "d1") -> i32 = -216;
    pub fn ExamineFH(file: Bptr = "d1", info: *mut FileInfo = "d2") -> i32 = -390;
    pub fn SetFileDate(name: Str = "d1", date: *const Date = "d2") -> i32 = -396;
    pub fn NameFromLock(lock: Bptr = "d1", buffer: *mut u8 = "d2", length: i32 = "d3") -> i32 = -402;
    pub fn SetFileSize(file: Bptr = "d1", position: i32 = "d2", mode: i32 = "d3") -> i32 = -456;
    pub fn Fault(code: i32 = "d1", header: Str = "d2", buffer: *mut u8 = "d3", length: i32 = "d4") -> i32 = -468;
    pub fn CreateNewProc(tags: *const Tag = "d1") -> *mut Process = -498;
    pub fn GetProgramName(buffer: *mut u8 = "d1", length: i32 = "d2") -> i32 = -576;
    pub fn SystemTagList(command: Str = "d1", tags: *const Tag = "d2") -> i32 = -606;
    pub fn SetVar(name: Str = "d1", buffer: *const u8 = "d2", size: i32 = "d3", flags: u32 = "d4") -> i32 = -900;
    pub fn GetVar(name: Str = "d1", buffer: *mut u8 = "d2", size: i32 = "d3", flags: u32 = "d4") -> i32 = -906;
    pub fn DeleteVar(name: Str = "d1", flags: u32 = "d2") -> i32 = -912;
}

pub const MODE_OLDFILE: i32 = 1005;
pub const MODE_NEWFILE: i32 = 1006;
pub const MODE_READWRITE: i32 = 1004;
pub const SHARED_LOCK: i32 = -2;
pub const OFFSET_BEGINNING: i32 = -1;
pub const OFFSET_CURRENT: i32 = 0;
pub const OFFSET_END: i32 = 1;

pub const ERROR_NO_FREE_STORE: i32 = 103;
pub const ERROR_OBJECT_IN_USE: i32 = 202;
pub const ERROR_OBJECT_EXISTS: i32 = 203;
pub const ERROR_OBJECT_NOT_FOUND: i32 = 205;
pub const ERROR_NO_MORE_ENTRIES: i32 = 232;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Tag {
    pub tag: u32,
    pub data: u32,
}
pub const TAG_END: Tag = Tag { tag: 0, data: 0 };

#[repr(C)]
pub struct Node {
    pub succ: *mut Node,
    pub pred: *mut Node,
    pub kind: u8,
    pub pri: i8,
    pub name: Str,
}

#[repr(C)]
pub struct List {
    pub head: *mut Node,
    pub tail: *mut Node,
    pub tail_pred: *mut Node,
    pub kind: u8,
    pub pad: u8,
}

#[repr(C)]
pub struct MsgPort {
    pub node: Node,
    pub flags: u8,
    pub sig_bit: u8,
    pub sig_task: *mut Process,
    pub list: List,
}

#[repr(C)]
pub struct Message {
    pub node: Node,
    pub reply_port: *mut MsgPort,
    pub length: u16,
}

/// `struct Process`, which starts with a `struct Task`.
#[repr(C)]
pub struct Process {
    pub node: Node,
    pub flags: u8,
    pub state: u8,
    pub id_nest: i8,
    pub td_nest: i8,
    pub sig_alloc: u32,
    pub sig_wait: u32,
    pub sig_recvd: u32,
    pub sig_except: u32,
    pub trap_alloc: u32,
    pub except_data: *mut c_void,
    pub except_code: *mut c_void,
    pub trap_data: *mut c_void,
    pub trap_code: *mut c_void,
    pub sp_reg: *mut u8,
    pub sp_lower: *mut u8,
    pub sp_upper: *mut u8,
    pub switch: *mut c_void,
    pub launch: *mut c_void,
    pub mem_entry: List,
    pub user_data: *mut c_void,
    pub msg_port: MsgPort,
    pub pad: i16,
    pub seg_list: Bptr,
    pub stack_size: i32,
    pub glob_vec: *mut c_void,
    pub task_num: i32,
    pub stack_base: Bptr,
    pub result2: i32,
    pub current_dir: Bptr,
    pub cis: Bptr,
    pub cos: Bptr,
    pub console_task: *mut c_void,
    pub file_system_task: *mut c_void,
    /// Not zero if started from the shell.
    pub cli: Bptr,
    pub return_addr: *mut c_void,
    pub pkt_wait: *mut c_void,
    pub window_ptr: *mut c_void,
    pub home_dir: Bptr,
    pub proc_flags: i32,
    pub exit_code: *mut c_void,
    pub exit_data: i32,
    pub arguments: *mut u8,
    pub local_vars: List2,
}

/// `struct MinList`.
#[repr(C)]
pub struct List2 {
    pub head: *mut Node,
    pub tail: *mut Node,
    pub tail_pred: *mut Node,
}

const _: () = {
    assert!(core::mem::size_of::<MsgPort>() == 34);
    assert!(core::mem::offset_of!(Process, sp_lower) == 58);
    assert!(core::mem::offset_of!(Process, msg_port) == 92);
    assert!(core::mem::offset_of!(Process, cli) == 172);
    assert!(core::mem::offset_of!(Process, local_vars) == 208);
    assert!(core::mem::size_of::<FileInfo>() == 260);
};

/// `struct DateStamp`: days since 1 January 1978, minutes and 1/50 seconds.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Date {
    pub days: i32,
    pub minutes: i32,
    pub ticks: i32,
}

/// `struct FileInfoBlock`. Must stand at an address that is a multiple of 4.
#[repr(C, align(4))]
#[derive(Clone)]
pub struct FileInfo {
    pub disk_key: i32,
    pub dir_entry_type: i32,
    pub name: [u8; 108],
    pub protection: i32,
    pub entry_type: i32,
    pub size: i32,
    pub num_blocks: i32,
    pub date: Date,
    pub comment: [u8; 80],
    pub owner: u32,
    pub reserved: [u8; 32],
}
impl FileInfo {
    pub const EMPTY: Self = unsafe { core::mem::zeroed() };
    pub fn is_dir(&self) -> bool {
        self.dir_entry_type > 0
    }
    pub fn name(&self) -> &[u8] {
        let n = self.name.iter().position(|c| *c == 0).unwrap_or(self.name.len());
        &self.name[..n]
    }
}

/// `struct StackSwapStruct`.
#[repr(C)]
pub struct StackSwap {
    pub lower: *mut u8,
    pub upper: *mut u8,
    pub pointer: *mut u8,
}
