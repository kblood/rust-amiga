//! The hard disk image, with the `hdf` feature only. The sectors of the disk come from the file `DH0:<name of the game>.adf` through
//! dos.library instead of from the floppy: the file is an Amiga disk image in a partition of the hard disk, so its sectors are read
//! and written as the disk's are. Without a file the floppy is used as before.

use crate::{disk::Fault, os};
use amiga_bare_format::disk::SECTOR;

/// The open file, or 0 when there is none.
pub(crate) struct Image {
    file: u32,
    /// What the last `begin` got.
    pending: Result<(), Fault>,
}

impl Image {
    pub(crate) const fn new() -> Image {
        Image { file: 0, pending: Ok(()) }
    }
    /// Opens the image if it is there. Returns whether it is open.
    pub(crate) fn open(&mut self) -> bool {
        // SAFETY: dos.library is open from the start (`machine::start`), or the call gives 0.
        self.file = unsafe { os::Open(crate::IMAGE.as_ptr().cast(), os::MODE_OLD) };
        self.file != 0
    }
    pub(crate) fn on(&self) -> bool {
        self.file != 0
    }
    pub(crate) fn read(&mut self, sector: usize, to: &mut [u8]) -> Result<(), Fault> {
        self.seek(sector)?;
        // SAFETY: `file` is open, and `to` is ours for the call.
        if unsafe { os::Read(self.file, to.as_mut_ptr(), to.len() as i32) } != to.len() as i32 {
            return Err(Fault::Broken(-1));
        }
        Ok(())
    }
    pub(crate) fn write(&mut self, sector: usize, from: &mut [u8]) -> Result<(), Fault> {
        self.seek(sector)?;
        // SAFETY: `file` is open, and `from` is ours for the call.
        if unsafe { os::Write(self.file, from.as_mut_ptr(), from.len() as i32) } != from.len() as i32 {
            return Err(Fault::Broken(-1));
        }
        Ok(())
    }
    /// # Safety
    /// As for `Disk::begin`: the bytes are ours until `end`.
    pub(crate) unsafe fn begin(&mut self, sector: usize, to: *mut u8, bytes: usize) {
        // SAFETY: as the caller promises.
        let to = unsafe { core::slice::from_raw_parts_mut(to, bytes) };
        self.pending = self.read(sector, to);
    }
    pub(crate) fn end(&mut self) -> Result<(), Fault> {
        self.pending
    }
    fn seek(&mut self, sector: usize) -> Result<(), Fault> {
        // SAFETY: `file` is open or 0; dos.library answers a bad one with an error.
        if unsafe { os::Seek(self.file, (sector * SECTOR) as i32, os::BEGINNING) } < 0 {
            return Err(Fault::Broken(-1));
        }
        Ok(())
    }
}
