use crate::io;
use crate::sys::pal::rt::{console, os};

pub struct Stdin;
pub struct Stdout;
pub type Stderr = Stdout;

impl Stdin {
    pub const fn new() -> Stdin {
        Stdin
    }
}
impl io::Read for Stdin {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        console::read(console::input(), buf).map_err(io::Error::from_raw_os_error)
    }
}

/// Programs of AmigaOS have one output for text and errors; the shell redirects both.
impl Stdout {
    pub const fn new() -> Stdout {
        Stdout
    }
}

/// How many bytes at the start are whole characters.
fn whole(text: &[u8]) -> usize {
    match str::from_utf8(text) {
        Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => e.valid_up_to(),
        _ => text.len(),
    }
}

impl io::Write for Stdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let to = console::output();
        // The console shows Latin-1. Files and pipes get the bytes as they are.
        if !buf.is_ascii() && to != 0 && unsafe { os::IsInteractive(to) } != 0 {
            let n = whole(buf);
            console::print(&crate::sys::pal::to_latin1(&buf[..n]));
            return Ok(n);
        }
        console::write(to, buf).map_err(io::Error::from_raw_os_error)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub const STDIN_BUF_SIZE: usize = 1024;

pub fn is_ebadf(_err: &io::Error) -> bool {
    false
}

pub fn panic_output() -> Option<impl io::Write> {
    Some(Stderr::new())
}
