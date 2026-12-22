//! Text in and out: the shell's streams, or a window of its own if started from Workbench.
use super::os::*;
use core::sync::atomic::{AtomicI32, Ordering::Relaxed};

static WINDOW: AtomicI32 = AtomicI32::new(0);

fn window() -> Bptr {
    let mut w = WINDOW.load(Relaxed);
    if w == 0 {
        // Opens at the first text and stays until its user closes it.
        w = unsafe { Open(c"CON:20/20/600/200/Rust/AUTO/CLOSE/WAIT".as_ptr(), MODE_NEWFILE) };
        WINDOW.store(w, Relaxed);
    }
    w
}

pub(super) fn output_if_any() -> Bptr {
    unsafe { Output() }
}
pub(super) fn input_if_any() -> Bptr {
    unsafe { Input() }
}

pub fn output() -> Bptr {
    match unsafe { Output() } {
        0 => window(),
        o => o,
    }
}

pub fn input() -> Bptr {
    match unsafe { Input() } {
        0 => window(),
        o => o,
    }
}

/// Number of bytes written, or the error code of dos.library.
pub fn write(file: Bptr, text: &[u8]) -> Result<usize, i32> {
    if file == 0 {
        return Ok(text.len()); // no console: as if written
    }
    match unsafe { Write(file, text.as_ptr(), text.len().min(1 << 30) as i32) } {
        n if n < 0 => Err(unsafe { IoErr() }),
        n => Ok(n as usize),
    }
}

pub fn read(file: Bptr, buffer: &mut [u8]) -> Result<usize, i32> {
    if file == 0 {
        return Ok(0);
    }
    match unsafe { Read(file, buffer.as_mut_ptr(), buffer.len().min(1 << 30) as i32) } {
        n if n < 0 => Err(unsafe { IoErr() }),
        n => Ok(n as usize),
    }
}

/// Writes all of it and forgets errors.
pub fn print(mut text: &[u8]) {
    let o = output();
    while !text.is_empty() {
        match write(o, text) {
            Ok(n) if n > 0 => text = &text[n..],
            _ => return,
        }
    }
}

pub(super) unsafe fn close() {
    let w = WINDOW.swap(0, Relaxed);
    if w != 0 {
        Close(w);
    }
}
