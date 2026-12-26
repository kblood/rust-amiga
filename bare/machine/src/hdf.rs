//! What `disk.rs` is in the other builds, for a game that was started from a hard disk (feature `hdf`): the disks of the game are files
//! in the folder it was started from, `<name of the game>-1.adf` and so on, each as if it lay in a drive of its own. Their sectors are
//! read and written through dos.library, so whatever file system and controller the machine has will do. No floppy is asked for.

pub use crate::fault::Fault;
use crate::os;
use amiga_bare_format::disk::SECTOR;

/// So many disks at most: their number is one digit.
pub const DRIVES: u8 = 8;

/// The files that are open; 0 where there is none.
pub struct Disk {
    files: [u32; DRIVES as usize],
    unit: u8,
    /// What the last `begin` got.
    pending: Result<(), Fault>,
}

impl Disk {
    /// Opens all that are there.
    ///
    /// # Safety
    /// Once, before all memory is taken, in a task that AmigaDOS has started.
    pub(crate) unsafe fn new(_request: *mut os::Request) -> Disk {
        let mut files = [0; DRIVES as usize];
        // SAFETY: as the caller promises; the name ends with a zero, and dos.library reads it only during the call.
        unsafe {
            if os::open_dos() {
                let mut name = crate::IMAGE;
                for (nr, file) in (b'1'..).zip(&mut files) {
                    name[crate::IMAGE_NR] = nr;
                    *file = os::Open(name.as_ptr(), os::MODE_OLD);
                    if *file == 0 {
                        break;
                    }
                }
            }
        }
        Disk { files, unit: 0, pending: Ok(()) }
    }
    /// The disk that the orders go to now.
    pub fn selected(&self) -> u8 {
        self.unit
    }
    /// Chooses the disk for the orders that follow. Returns whether there is such a file.
    pub fn select(&mut self, drive: u8) -> bool {
        let there = self.files.get(drive as usize).is_some_and(|f| *f != 0);
        if there {
            self.unit = drive;
        }
        there
    }
    /// The file of the disk that is selected, at that sector.
    fn at(&mut self, sector: usize) -> Result<u32, Fault> {
        let file = self.files[self.unit as usize];
        if file == 0 {
            return Err(Fault::NoDisk);
        }
        // SAFETY: `file` is open.
        if unsafe { os::Seek(file, (sector * SECTOR) as i32, os::BEGINNING) } < 0 {
            return Err(Fault::Broken(-1));
        }
        Ok(file)
    }
    /// Reads whole sectors, to any memory.
    pub fn read(&mut self, sector: usize, to: &mut [u8]) -> Result<(), Fault> {
        let file = self.at(sector)?;
        // SAFETY: `file` is open, and `to` is ours for the call.
        let count = unsafe { os::Read(file, to.as_mut_ptr(), to.len() as i32) };
        if count == to.len() as i32 { Ok(()) } else { Err(Fault::Broken(-1)) }
    }
    /// The same; AmigaDOS has no other way than to wait for it, so [`Disk::end`] only tells how it went.
    ///
    /// # Safety
    /// The bytes belong to the disk until `end`.
    pub unsafe fn begin(&mut self, sector: usize, to: *mut u8, bytes: usize) {
        // SAFETY: as the caller promises.
        let to = unsafe { core::slice::from_raw_parts_mut(to, bytes) };
        self.pending = self.read(sector, to);
    }
    pub fn done(&mut self) -> bool {
        true
    }
    pub fn end(&mut self) -> Result<(), Fault> {
        self.pending
    }
    pub fn write(&mut self, sector: usize, from: &mut [u8]) -> Result<(), Fault> {
        let file = self.at(sector)?;
        // SAFETY: `file` is open, and `from` is ours for the call.
        let count = unsafe { os::Write(file, from.as_mut_ptr(), from.len() as i32) };
        if count == from.len() as i32 {
            return Ok(());
        }
        // 214 and 223 of AmigaDOS: the disk, or the file, is protected.
        // SAFETY: right behind the call that failed.
        Err(if matches!(unsafe { os::IoErr() }, 214 | 223) { Fault::Protected } else { Fault::Broken(-1) })
    }
    pub fn there(&mut self) -> bool {
        self.files[self.unit as usize] != 0
    }
    /// Nobody takes a file out, or protects it, while the game runs: the write itself tells.
    pub fn changes(&mut self) -> u32 {
        0
    }
    pub fn protected(&mut self) -> bool {
        false
    }
    pub fn motor(&mut self, _on: bool) {}
    pub fn forget(&mut self) {}
    pub fn clear(&mut self) -> Result<(), Fault> {
        Ok(())
    }
}
