//! The saved game: one, in the two tracks of the last cylinder by turns. The older one is written over, so a disk that is taken out
//! too early costs only the last save.

use crate::{
    disk::{Disk, Fault},
    memory::Pool,
    parts::which,
};
use amiga_bare_format::disk::{Kind, SAVE_HEAD, SAVES_AT, SECTOR, TRACK, open, seal};
use core::marker::PhantomData;

/// Bytes that a saved game can have.
pub const ROOM: usize = TRACK - SAVE_HEAD;

pub struct Saves<K> {
    /// A track in chip memory.
    track: &'static mut [u8],
    stamp: u32,
    kinds: PhantomData<K>,
}

impl<K: Kind> Saves<K> {
    /// `stamp`: [`crate::parts::Parts::stamp`]. Saved games of another story are not seen.
    pub fn new(chip: &mut Pool, stamp: u32) -> Option<Saves<K>> {
        Some(Saves { track: chip.take(TRACK)?, stamp, kinds: PhantomData })
    }

    fn read(&mut self, disk: &mut Disk, nr: usize) -> Result<Option<u32>, Fault> {
        match disk.read(SAVES_AT + nr * (TRACK / SECTOR), self.track) {
            Ok(()) => Ok(open::<K>(self.track, self.stamp).map(|g| g.0)),
            Err(Fault::Broken(_)) => Ok(None), // the other one may still be good
            Err(f) => Err(f),
        }
    }
    /// Which track holds the newer game, and its number.
    fn newest(&mut self, disk: &mut Disk) -> Result<Option<(usize, u32)>, Fault> {
        disk.forget();
        // Before anything is written: is this our disk at all?
        if which::<K>(disk, self.track, self.stamp)? != Some(0) {
            return Err(Fault::WrongDisk);
        }
        let first = self.read(disk, 0)?.map(|n| (0, n));
        let second = self.read(disk, 1)?.map(|n| (1, n));
        Ok(if second.map(|s| s.1) > first.map(|f| f.1) { second } else { first })
    }

    /// The last game that was saved, or none.
    pub fn load(&mut self, disk: &mut Disk) -> Result<Option<&[u8]>, Fault> {
        let found = self.get(disk);
        disk.motor(false);
        Ok(if found? { open::<K>(self.track, self.stamp).map(|g| g.1) } else { None })
    }
    fn get(&mut self, disk: &mut Disk) -> Result<bool, Fault> {
        let found = self.newest(disk)?;
        // The second track is what was read last.
        if let Some((0, _)) = found {
            self.read(disk, 0)?;
        }
        Ok(found.is_some())
    }

    /// `write` puts the game into the bytes that it gets, [`ROOM`] of them, and tells how many it took.
    pub fn save(&mut self, disk: &mut Disk, write: impl FnOnce(&mut [u8]) -> usize) -> Result<(), Fault> {
        let done = self.put(disk, write);
        disk.motor(false);
        done
    }
    fn put(&mut self, disk: &mut Disk, write: impl FnOnce(&mut [u8]) -> usize) -> Result<(), Fault> {
        let last = self.newest(disk)?;
        if disk.protected() {
            return Err(Fault::Protected);
        }
        let (nr, number) = last.map_or((0, 1), |(nr, number)| (1 - nr, number + 1));
        let long = write(&mut self.track[SAVE_HEAD..]).min(ROOM);
        seal::<K>(self.track, self.stamp, number, long);
        disk.write(SAVES_AT + nr * (TRACK / SECTOR), self.track)?;
        // Read again from the disk itself: a save that can not be loaded is none.
        disk.forget();
        if self.read(disk, nr)? == Some(number) { Ok(()) } else { Err(Fault::Broken(0)) }
    }
}
