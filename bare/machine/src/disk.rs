//! The disks in the drives, sector by sector, through trackdisk.device. The `hdf` build reads and writes the hard disk image
//! instead, see `hdf.rs`. The `two` build has a second drive, DF1, with its own request (opened when it is first selected); the
//! other builds have drive 0 only.
//!
//! `select` chooses the drive for the orders that follow. A read that is begun is finished on the drive that began it, even when
//! the selection has changed meanwhile.
//!
//! On Kickstart 1.3 that device decodes with the blitter: whoever owns the blitter must give it back before he waits for a read, or
//! the game stands still. `amiga-bare-screen` owns it only while it draws.

use crate::os;
use amiga_bare_format::disk::SECTOR;
#[cfg(feature = "two")]
use core::cell::UnsafeCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    NoDisk,
    Protected,
    /// Not one of ours, or not the one that was asked for.
    WrongDisk,
    /// Anything else, with the number of the device.
    Broken(i8),
}

/// How many drives the program uses: two with the `two` feature, else one.
pub const DRIVES: u8 = if cfg!(feature = "two") { 2 } else { 1 };

pub struct Disk {
    /// Drive 0: the request that the boot block gave.
    request: *mut os::Request,
    /// Drive 1, with the `two` feature: null until it is first selected.
    #[cfg(feature = "two")]
    drive1: *mut os::Request,
    /// The drive that the next order goes to, and the drive of the read that was begun last (which `done` and `end` wait for).
    #[cfg(feature = "two")]
    unit: u8,
    #[cfg(feature = "two")]
    flight: u8,
    #[cfg(feature = "hdf")]
    image: crate::hdf::Image,
}

/// The request and port of drive 1: written once, when the drive is first used, and used by nobody else.
#[cfg(feature = "two")]
struct Shared<T>(UnsafeCell<T>);
// SAFETY: the program has one task that uses them, and they are written before they are used.
#[cfg(feature = "two")]
unsafe impl<T> Sync for Shared<T> {}
#[cfg(feature = "two")]
static DRIVE1: Shared<os::Request> = Shared(UnsafeCell::new(os::Request::new()));
#[cfg(feature = "two")]
static DRIVE1_PORT: Shared<os::Port> = Shared(UnsafeCell::new(os::Port::new()));

const READ: u16 = 2;
const WRITE: u16 = 3;
const UPDATE: u16 = 4;
const CLEAR: u16 = 5;
const MOTOR: u16 = 9;
const CHANGES: u16 = 13;
const CHANGED: u16 = 14;
const PROTECTED: u16 = 15;

impl Disk {
    pub(crate) unsafe fn new(request: *mut os::Request) -> Disk {
        Disk {
            request,
            #[cfg(feature = "two")]
            drive1: core::ptr::null_mut(),
            #[cfg(feature = "two")]
            unit: 0,
            #[cfg(feature = "two")]
            flight: 0,
            #[cfg(feature = "hdf")]
            image: crate::hdf::Image::new(),
        }
    }

    /// With the `hdf` feature: the sectors come from the hard disk image `DH0:<name of the game>.adf` from now on, if it is there. Returns
    /// whether it is.
    #[cfg(feature = "hdf")]
    pub fn use_hdf(&mut self) -> bool {
        // dos.library may still be missing while the boot block runs: wait for it, a minute at most, and never call through a null base.
        for _ in 0..3000 {
            // SAFETY: exec is open from the start; the library is only used once it is open.
            if unsafe { os::open_dos() } {
                return self.image.open();
            }
            crate::time::wait_tick();
        }
        false
    }

    /// The drive that the orders go to now.
    pub fn selected(&self) -> u8 {
        self.drive()
    }

    /// Chooses the drive for the orders that follow: 0, or 1 with the `two` feature. Returns whether it can be used.
    pub fn select(&mut self, drive: u8) -> bool {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            return drive == 0;
        }
        self.choose(drive)
    }

    #[cfg(not(feature = "two"))]
    fn choose(&mut self, drive: u8) -> bool {
        drive == 0
    }
    #[cfg(feature = "two")]
    fn choose(&mut self, drive: u8) -> bool {
        match drive {
            0 => self.unit = 0,
            1 => {
                if self.drive1.is_null() {
                    // SAFETY: the static request and port belong to this only; they stay where they are for ever.
                    let open = unsafe { os::Request::open_unit(DRIVE1.0.get(), DRIVE1_PORT.0.get(), c"trackdisk.device", 1) };
                    if open {
                        self.drive1 = DRIVE1.0.get();
                    }
                }
                if self.drive1.is_null() {
                    return false;
                }
                self.unit = 1;
            }
            _ => return false,
        }
        true
    }

    /// The drive of the next order.
    #[cfg(not(feature = "two"))]
    fn drive(&self) -> u8 {
        0
    }
    #[cfg(feature = "two")]
    fn drive(&self) -> u8 {
        self.unit
    }
    /// The drive of the read that was begun last.
    #[cfg(not(feature = "two"))]
    fn flight(&self) -> u8 {
        0
    }
    #[cfg(feature = "two")]
    fn flight(&self) -> u8 {
        self.flight
    }
    #[cfg(not(feature = "two"))]
    fn begun(&mut self, _drive: u8) {}
    #[cfg(feature = "two")]
    fn begun(&mut self, drive: u8) {
        self.flight = drive;
    }

    /// The request of a drive. Null only for drive 1 before it is opened.
    #[cfg(not(feature = "two"))]
    fn req(&self, _drive: u8) -> *mut os::Request {
        self.request
    }
    #[cfg(feature = "two")]
    fn req(&self, drive: u8) -> *mut os::Request {
        if drive == 0 { self.request } else { self.drive1 }
    }

    fn ask(&mut self, command: u16, sector: usize, data: *mut u8, bytes: usize) {
        let request = self.req(self.drive());
        // SAFETY: the request of the drive that was selected, used by nobody else.
        unsafe {
            (*request).command = command;
            (*request).flags = 0;
            (*request).offset = (sector * SECTOR) as u32;
            (*request).data = data.cast();
            (*request).length = bytes as u32;
        }
    }
    fn go(&mut self, command: u16, sector: usize, data: *mut u8, bytes: usize) -> Result<u32, Fault> {
        let request = self.req(self.drive());
        if request.is_null() {
            return Err(Fault::NoDisk);
        }
        self.ask(command, sector, data, bytes);
        // Not `DoIO`: with that AROS does some orders in our own task, and there we wait for ever if the drive's task is busy.
        // SAFETY: as above.
        unsafe {
            os::SendIO(request);
            match os::WaitIO(request) as i8 {
                0 => Ok((*request).actual),
                n => Err(fault(n)),
            }
        }
    }

    /// Reads whole sectors. `to` must be chip memory and a multiple of 512 bytes long. The motor stays on.
    pub fn read(&mut self, sector: usize, to: &mut [u8]) -> Result<(), Fault> {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            return self.image.read(sector, to);
        }
        self.go(READ, sector, to.as_mut_ptr(), to.len()).map(|_| ())
    }
    /// The same, but the program goes on meanwhile. Nothing else may be asked of the disk until [`Disk::end`].
    ///
    /// # Safety
    /// The bytes belong to the disk until `end`.
    pub unsafe fn begin(&mut self, sector: usize, to: *mut u8, bytes: usize) {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            // SAFETY: as the caller promises.
            unsafe { self.image.begin(sector, to, bytes) };
            return;
        }
        let drive = self.drive();
        self.begun(drive);
        self.ask(READ, sector, to, bytes);
        unsafe { os::SendIO(self.req(drive)) }
    }
    /// Whether `end` would not have to wait.
    pub fn done(&mut self) -> bool {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            return true;
        }
        // SAFETY: `begin` has sent it.
        unsafe { !os::CheckIO(self.req(self.flight())).is_null() }
    }
    pub fn end(&mut self) -> Result<(), Fault> {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            return self.image.end();
        }
        // SAFETY: `begin` has sent it.
        match unsafe { os::WaitIO(self.req(self.flight())) } as i8 {
            0 => Ok(()),
            n => Err(fault(n)),
        }
    }
    /// Writes whole sectors from chip memory and waits until they are on the disk.
    pub fn write(&mut self, sector: usize, from: &mut [u8]) -> Result<(), Fault> {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            return self.image.write(sector, from);
        }
        self.go(WRITE, sector, from.as_mut_ptr(), from.len())?;
        self.go(UPDATE, 0, core::ptr::null_mut(), 0).map(|_| ())
    }
    pub fn motor(&mut self, on: bool) {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            return;
        }
        let _ = self.go(MOTOR, 0, core::ptr::null_mut(), on as usize);
    }
    /// Whether a disk is in the drive.
    pub fn there(&mut self) -> bool {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            return true;
        }
        self.go(CHANGED, 0, core::ptr::null_mut(), 0) == Ok(0)
    }
    pub fn protected(&mut self) -> bool {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            return false;
        }
        self.go(PROTECTED, 0, core::ptr::null_mut(), 0).is_ok_and(|n| n != 0)
    }
    /// How often a disk was put in or taken out.
    pub fn changes(&mut self) -> u32 {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            return 0;
        }
        self.go(CHANGES, 0, core::ptr::null_mut(), 0).unwrap_or(0)
    }
    /// Forgets what the device still holds: the next read asks the disk itself.
    pub fn forget(&mut self) {
        let _ = self.clear();
    }
    /// The same order, and whether the device took it.
    pub fn clear(&mut self) -> Result<(), Fault> {
        #[cfg(feature = "hdf")]
        if self.image.on() {
            return Ok(());
        }
        self.go(CLEAR, 0, core::ptr::null_mut(), 0).map(|_| ())
    }
}

fn fault(number: i8) -> Fault {
    match number {
        28 => Fault::Protected,
        29 => Fault::NoDisk,
        n => Fault::Broken(n),
    }
}
