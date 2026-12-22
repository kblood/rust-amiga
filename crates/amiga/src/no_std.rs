//! Console, arguments, allocator and panic handler for programs without `std`.
use crate::rt::{clock, console, heap, start, task};
use alloc::string::String;
use core::alloc::{GlobalAlloc, Layout};
use core::ffi::{CStr, c_char};
use core::fmt::{self, Write};

struct Heap;
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        heap::alloc(l.size(), l.align())
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        heap::alloc_zeroed(l.size(), l.align())
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        heap::free(p, l.size(), l.align())
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        heap::realloc(p, l.size(), l.align(), new)
    }
}
#[global_allocator]
static HEAP: Heap = Heap;

/// Collects text on the stack, so that a line is one call of dos.library and not many.
struct Out {
    buffer: [u8; 256],
    used: usize,
}
impl Out {
    fn flush(&mut self) {
        console::print(&self.buffer[..self.used]);
        self.used = 0;
    }
}
impl Write for Out {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if s.len() > self.buffer.len() - self.used {
            self.flush();
        }
        if s.len() > self.buffer.len() {
            console::print(s.as_bytes());
        } else {
            self.buffer[self.used..self.used + s.len()].copy_from_slice(s.as_bytes());
            self.used += s.len();
        }
        Ok(())
    }
}

#[doc(hidden)]
pub fn print(a: fmt::Arguments) {
    if let Some(s) = a.as_str() {
        return console::print(s.as_bytes());
    }
    let mut o = Out { buffer: [0; 256], used: 0 };
    let _ = o.write_fmt(a);
    o.flush();
}

#[macro_export]
macro_rules! print {
    ($($t:tt)*) => { $crate::print(::core::format_args!($($t)*)) };
}
#[macro_export]
macro_rules! println {
    () => { $crate::print(::core::format_args!("\n")) };
    ($($t:tt)*) => { $crate::print(::core::format_args!("{}\n", ::core::format_args!($($t)*))) };
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    println!("{info}");
    task::exit(20)
}

/// What `main` may return.
pub trait Report {
    fn report(self) -> i32;
}
impl Report for () {
    fn report(self) -> i32 {
        0
    }
}
impl Report for i32 {
    fn report(self) -> i32 {
        self
    }
}
impl<T: Report, E: fmt::Debug> Report for Result<T, E> {
    fn report(self) -> i32 {
        match self {
            Ok(x) => x.report(),
            Err(e) => {
                println!("Error: {e:?}");
                10
            }
        }
    }
}

/// Names the function a program without `std` begins with.
#[macro_export]
macro_rules! main {
    ($f:path) => {
        const _: () = {
            #[unsafe(export_name = "main")]
            extern "C" fn amiga_main(_: i32, _: *const *const u8) -> i32 {
                $crate::Report::report($f())
            }
        };
    };
}

/// Ends the program. AmigaOS calls 5 a warning, 10 an error and 20 a failure.
pub fn exit(code: i32) -> ! {
    task::exit(code)
}

/// The program's name and its arguments, taken as Latin-1 as AmigaOS writes them.
pub fn args() -> impl Iterator<Item = String> {
    let a = start::args();
    (0..a.argc as usize).map(|i| unsafe {
        CStr::from_ptr(*a.argv.add(i) as *const c_char).to_bytes().iter().map(|c| *c as char).collect()
    })
}

/// A moment, to measure time with.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Instant(u64);
impl Instant {
    pub fn now() -> Self {
        Instant(clock::nanos())
    }
    pub fn elapsed(self) -> core::time::Duration {
        core::time::Duration::from_nanos(clock::nanos() - self.0)
    }
}

/// Lets other tasks run for this time.
pub fn sleep(d: core::time::Duration) {
    task::sleep(d.as_nanos() as u64)
}
