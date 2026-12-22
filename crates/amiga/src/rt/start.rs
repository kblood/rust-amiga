//! Start-up code: from the shell or from Workbench to `main`, and back.
use super::os::*;
use core::ptr::{addr_of, addr_of_mut, null, null_mut};

#[allow(non_upper_case_globals)]
unsafe extern "C" {
    fn main(argc: i32, argv: *const *const u8) -> i32;
    /// Set by `amiga-ld --stack=BYTES`.
    static amiga_stack_size: u32;
    /// Calls a function on another stack. In `amiga-ld`, for LLVM's assembler reads no usual 68k syntax.
    fn amiga_on_stack(swap: *mut StackSwap, f: extern "C" fn() -> i32) -> i32;
    /// Ends the call `amiga_on_stack` has made, from anywhere.
    fn amiga_leave(code: i32) -> !;
}

pub(super) fn leave(code: i32) -> ! {
    unsafe { amiga_leave(code) }
}

#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
static amiga_dos_base: Base = Base::new();

static mut COMMAND: (*const u8, u32) = (null(), 0);
static mut WB_MESSAGE: *mut Message = null_mut();
static mut ARGS: Args = Args { argc: 0, argv: null() };

pub struct Args {
    pub argc: i32,
    /// `argc` strings that end with a zero byte, then a null pointer.
    pub argv: *const *const u8,
}

pub fn args() -> &'static Args {
    unsafe { &*addr_of!(ARGS) }
}

/// The message Workbench sent, null if started from the shell. It lists the icons.
pub fn workbench_message() -> *mut Message {
    unsafe { WB_MESSAGE }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn amiga_start(length: u32, command: *const u8) -> i32 {
    let me = FindTask(null());
    if (*me).cli == 0 {
        WaitPort(addr_of_mut!((*me).msg_port));
        WB_MESSAGE = GetMsg(addr_of_mut!((*me).msg_port));
    } else {
        COMMAND = (command, length);
    }
    let mut code = 20;
    let dos = OpenLibrary(c"dos.library".as_ptr(), 37);
    if !dos.is_null() {
        DOS.set(dos);
        code = with_stack(me);
        CloseLibrary(dos);
    }
    if !WB_MESSAGE.is_null() {
        // Workbench unloads the program as soon as it has the answer: not before we have gone.
        Forbid();
        ReplyMsg(WB_MESSAGE);
    }
    code
}

unsafe fn with_stack(me: *mut Process) -> i32 {
    // The present stack stays if it is as large as wanted; the call goes through StackSwap all the
    // same, so that `exit` works in one way only.
    let have = (*me).sp_upper as u32 - (*me).sp_lower as u32;
    let size = amiga_stack_size.max(have).next_multiple_of(16);
    let lower = AllocMem(size, MEMF_PUBLIC);
    if lower.is_null() {
        let text = b"Not enough memory for the stack\n";
        let out = Output();
        if out != 0 {
            Write(out, text.as_ptr(), text.len() as i32);
        }
        return 20;
    }
    let upper = lower.add(size as usize);
    let mut swap = StackSwap { lower, upper, pointer: upper };
    // A missing disk is an error for the program, not a question to the user.
    let window = core::mem::replace(&mut (*me).window_ptr, -1isize as _);
    let code = amiga_on_stack(&mut swap, run);
    let code = super::task::finish(code);
    super::own::close_all();
    (*me).window_ptr = window;
    super::console::close();
    super::clock::close();
    super::heap::free_all();
    FreeMem(lower, size);
    code
}

extern "C" fn run() -> i32 {
    unsafe {
        super::task::init();
        super::clock::open();
        split_command_line();
        main(ARGS.argc, ARGS.argv)
    }
}

/// Program name and arguments. Quotes and `*` work as in the shell: `"a b"`, and inside quotes
/// `*"` is a quote, `*N` a new line, `*E` an escape character and `**` an asterisk.
unsafe fn split_command_line() {
    let (text, length) = COMMAND;
    let length = length as usize;
    // Room for the name, a pointer for each word, and the words themselves.
    let most = length / 2 + 4;
    let table = super::heap::alloc(most * 4 + 256 + length + 4, 4) as *mut *const u8;
    if table.is_null() {
        leave(20);
    }
    let mut to = table.add(most) as *mut u8;
    let mut n = 0;
    let name = to;
    *to = 0;
    if text.is_null() || GetProgramName(to, 255) == 0 {
        *to = 0;
    }
    while *to != 0 {
        to = to.add(1);
    }
    to = to.add(1);
    *table.add(n) = name;
    n += 1;
    let mut i = 0;
    let at = |i: usize| if i < length { *text.add(i) } else { b'\n' };
    let end = |c: u8| c == b'\n' || c == 0;
    loop {
        while matches!(at(i), b' ' | b'\t') {
            i += 1;
        }
        if end(at(i)) {
            break;
        }
        *table.add(n) = to;
        n += 1;
        let quoted = at(i) == b'"';
        i += quoted as usize;
        loop {
            let mut c = at(i);
            if end(c) || (quoted && c == b'"') || (!quoted && matches!(c, b' ' | b'\t')) {
                i += (quoted && c == b'"') as usize;
                break;
            }
            if quoted && c == b'*' && !end(at(i + 1)) {
                i += 1;
                c = match at(i) {
                    b'n' | b'N' => b'\n',
                    b'e' | b'E' => 27,
                    c => c,
                };
            }
            *to = c;
            to = to.add(1);
            i += 1;
        }
        *to = 0;
        to = to.add(1);
    }
    *table.add(n) = null();
    ARGS = Args { argc: n as i32, argv: table };
}
