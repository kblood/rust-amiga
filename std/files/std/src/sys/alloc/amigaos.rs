use crate::alloc::Layout;
use crate::sys::pal::rt::heap;

#[inline]
pub unsafe fn alloc(layout: Layout) -> *mut u8 {
    unsafe { heap::alloc(layout.size(), layout.align()) }
}
#[inline]
pub unsafe fn alloc_zeroed(layout: Layout) -> *mut u8 {
    unsafe { heap::alloc_zeroed(layout.size(), layout.align()) }
}
#[inline]
pub unsafe fn dealloc(ptr: *mut u8, layout: Layout) {
    unsafe { heap::free(ptr, layout.size(), layout.align()) }
}
#[inline]
pub unsafe fn realloc(ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
    unsafe { heap::realloc(ptr, layout.size(), layout.align(), new_size) }
}
