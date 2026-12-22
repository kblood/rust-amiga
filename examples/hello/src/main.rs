#![no_std]
#![no_main]
extern crate alloc;
use core::fmt::Write;
struct W;
unsafe extern "C" { fn put(p:*const u8,n:usize); }
impl Write for W { fn write_str(&mut self,s:&str)->core::fmt::Result{ unsafe{put(s.as_ptr(),s.len())}; Ok(()) } }
#[panic_handler] fn p(_:&core::panic::PanicInfo)->!{loop{}}
#[unsafe(no_mangle)] pub extern "C" fn _start(x:f64)->i32{ let _=write!(W,"hi {} {:?}",x,core::hint::black_box([1u64,2,3])); 0}
struct A; unsafe impl core::alloc::GlobalAlloc for A{unsafe fn alloc(&self,_:core::alloc::Layout)->*mut u8{core::ptr::null_mut()} unsafe fn dealloc(&self,_:*mut u8,_:core::alloc::Layout){}}
#[global_allocator] static G:A=A;
