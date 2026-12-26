//! Parts from the disk. While the drive reads a track, the one before it is unpacked: a room takes no longer than the disk does,
//! and two tracks of chip memory are enough for a part of any size. It goes in steps, so that the game can go on meanwhile.

use crate::{
    Machine,
    disk::{DRIVES, Disk, Fault},
};
use amiga_bare_format::{
    disk::{Kind, LIST_AT, LIST_SECTORS, List, Part, SECTOR, TRACK, list_at},
    lz4::{OVER, Unpack},
};
use core::{
    marker::PhantomData,
    sync::atomic::{AtomicU16, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    NoMemory,
    /// The list does not have it.
    Unknown,
    /// This disk, counted from 0, must be put in; [`Parts::look`] tells when it is there. Then ask again.
    Disk(u8),
    Broken,
}

/// `K`: the kinds of parts of the game.
pub struct Parts<K> {
    list: List<'static>,
    /// The disk of this game that was seen last.
    disk: u8,
    /// Per drive: the disk that was found in it (`None`: not one of this game) and the count of changes when that was found out. It
    /// holds until the count moves; until then the drive is not asked again, see [`Parts::look`].
    held: [Option<(Option<u8>, u32)>; DRIVES as usize],
    /// With more than one drive: the one of the part on its way, selected again before each step of it.
    #[cfg(any(feature = "two", feature = "hdf"))]
    drive: u8,
    /// Two tracks in chip memory by turns, each with place for what was left over from the last one before it.
    tracks: [*mut u8; 2],
    load: Option<Load>,
    kinds: PhantomData<K>,
}

/// A part on its way into memory.
struct Load {
    part: Part,
    to: *mut u8,
    /// Bytes at `to`, and how many of them are there, if it stays packed.
    size: usize,
    done: usize,
    raw: bool,
    unpack: Unpack,
    /// The next sector to ask for, how many the drive reads now, and bytes of the part that nobody has asked for.
    at: usize,
    asked: usize,
    left: usize,
    /// Bytes that the drive brings now, and whether somebody has waited for them already.
    comes: usize,
    came: Option<Result<(), Fault>>,
    /// Which track is being unpacked, and what of it is still to do.
    now: usize,
    from: usize,
    until: usize,
}

const LIST: usize = LIST_SECTORS * SECTOR;
/// More than a track: [`Parts::step`] does all it can.
pub const ALL: usize = 2 * TRACK;

impl<K: Kind> Parts<K> {
    /// The disk in the drive is the first one: the program has just come from it. `kind`: whose list.
    pub fn new(machine: &mut Machine, kind: amiga_bare_format::Machine) -> Result<Parts<K>, Trouble> {
        let mut track = || machine.chip.take(OVER + TRACK).map(|t| t.as_mut_ptr());
        let tracks = [track().ok_or(Trouble::NoMemory)?, track().ok_or(Trouble::NoMemory)?];
        read_well(&mut machine.disk, list_at(kind), tracks[0], LIST_SECTORS).map_err(|_| Trouble::Broken)?;
        let list = machine.other.take(LIST).ok_or(Trouble::NoMemory)?;
        // SAFETY: a track is larger than the list.
        list.copy_from_slice(unsafe { core::slice::from_raw_parts(tracks[0], LIST) });
        let list = List::read::<K>(list).ok_or(Trouble::Broken)?;
        let (head, changes) = (list.head().disk, machine.disk.changes());
        let mut held = [None; DRIVES as usize];
        held[0] = Some((Some(head), changes));
        Ok(Parts {
            list,
            disk: head,
            held,
            #[cfg(any(feature = "two", feature = "hdf"))]
            drive: 0,
            tracks,
            load: None,
            kinds: PhantomData,
        })
    }

    /// All that there are, with their numbers.
    pub fn list(&self) -> List<'static> {
        self.list
    }
    pub fn find(&self, kind: K, id: u8, sub: u8) -> Option<usize> {
        self.list.find(kind, id, sub)
    }
    /// The disk that was last seen in the drive, counted from 0.
    pub fn drive(&self) -> u8 {
        self.disk
    }
    /// The stamp of the story, for saved games.
    pub fn stamp(&self) -> u32 {
        self.list.head().stamp
    }

    /// Whether disk `nr` of this game is in a drive now (drive 0 first), and that drive is selected for the orders that follow. Not
    /// while something is loaded.
    ///
    /// A drive is asked for its disk only when its count of changes has moved since the last answer: that spares the drive, and what
    /// is asked then takes about two seconds, see [`fresh`].
    pub fn look(&mut self, disk: &mut Disk, nr: u8) -> bool {
        see(8, seen(8).wrapping_add(1));
        see(0, nr as u16);
        for drive in 0..DRIVES {
            if !disk.select(drive) {
                continue;
            }
            let changes = disk.changes();
            see(1, changes as u16);
            let known = matches!(self.held[drive as usize], Some((_, then)) if then == changes);
            see(2, 2);
            if !known && !self.ask(disk, drive, changes) {
                continue;
            }
            if let Some((Some(here), _)) = self.held[drive as usize]
                && here == nr
            {
                self.disk = nr;
                see(7, nr as u16);
                return true;
            }
        }
        disk.select(0);
        see(7, self.disk as u16);
        false
    }

    /// Finds out which disk is in the drive that is selected. False: there is none, or it can not be read.
    fn ask(&mut self, disk: &mut Disk, drive: u8, changes: u32) -> bool {
        let there = disk.there();
        see(2, there as u16);
        if !there {
            // It may still turn from a read that failed.
            disk.motor(false);
            return false;
        }
        see(9, disk.clear().is_err() as u16);
        // SAFETY: nobody else uses the tracks now.
        let read = unsafe { core::slice::from_raw_parts_mut(self.tracks[0], SECTOR) };
        if fresh(disk, read).is_err() {
            return false;
        }
        let Ok(found) = which::<K>(disk, read, self.stamp()) else { return false };
        self.held[drive as usize] = Some((found, changes));
        true
    }

    /// Begins to load a part; [`Parts::step`] goes on with it. `raw`: it stays packed as it lies on the disk.
    ///
    /// # Safety
    /// `to` has place for `Part::size`, or `Part::stored` if it stays packed, and belongs to the disk until the part is there.
    pub unsafe fn begin(&mut self, disk: &mut Disk, nr: usize, to: *mut u8, raw: bool) -> Result<(), Trouble> {
        let part = self.list.part(nr);
        if !self.look(disk, part.disk) {
            return Err(Trouble::Disk(part.disk));
        }
        let raw = raw || !part.packed;
        let load = Load {
            part,
            to,
            size: if raw { part.stored } else { part.size } as usize,
            done: 0,
            raw,
            unpack: Unpack::new(),
            at: part.sector as usize,
            asked: 0,
            left: part.stored as usize,
            comes: 0,
            came: None,
            now: 0,
            from: 0,
            until: 0,
        };
        self.reserve(disk);
        self.load.insert(load).ask(disk, &self.tracks);
        Ok(())
    }
    /// Whether a part is on its way.
    pub fn loads(&self) -> bool {
        self.load.is_some()
    }

    /// Goes on with the part: unpacks up to `most` bytes of what has come, at least 1024 or [`ALL`], or takes the next track. `wait`:
    /// also when the drive must be waited for; then the blitter must be free. True: the part is there. After trouble nothing is on its way.
    pub fn step(&mut self, disk: &mut Disk, most: usize, wait: bool) -> Result<bool, Trouble> {
        self.reselect(disk);
        let Some(load) = &mut self.load else { return Ok(true) };
        let done = load.step(disk, &self.tracks, most, wait);
        if done != Ok(false) {
            if load.asked > 0 && load.came.is_none() {
                let _ = disk.end();
            }
            self.load = None;
        }
        done
    }
    /// Waits until the drive is free for something else. The part goes on afterwards.
    pub fn pause(&mut self, disk: &mut Disk) {
        self.reselect(disk);
        if let Some(load) = &mut self.load
            && load.asked > 0
            && load.came.is_none()
        {
            load.came = Some(disk.end());
        }
    }
}

impl<K: Kind> Parts<K> {
    /// Remembers the drive of the part that is begun (the look selected it).
    #[cfg(not(any(feature = "two", feature = "hdf")))]
    fn reserve(&mut self, _disk: &Disk) {}
    #[cfg(any(feature = "two", feature = "hdf"))]
    fn reserve(&mut self, disk: &Disk) {
        self.drive = disk.selected();
    }
    /// Selects the drive of the part on its way: other orders may have chosen another one since.
    #[cfg(not(any(feature = "two", feature = "hdf")))]
    fn reselect(&self, _disk: &mut Disk) {}
    #[cfg(any(feature = "two", feature = "hdf"))]
    fn reselect(&self, disk: &mut Disk) {
        disk.select(self.drive);
    }
}

impl Load {
    /// Up to the end of a track: the device reads whole ones.
    fn ask(&mut self, disk: &mut Disk, tracks: &[*mut u8; 2]) {
        self.asked = (TRACK / SECTOR - self.at % (TRACK / SECTOR)).min(self.left.div_ceil(SECTOR));
        self.comes = self.left.min(self.asked * SECTOR);
        self.left -= self.comes;
        if self.asked > 0 {
            // SAFETY: the drive writes behind the first `OVER` bytes of one track while we read the other one.
            unsafe { disk.begin(self.at, tracks[1 - self.now].add(OVER), self.asked * SECTOR) }
        }
        self.at += self.asked;
    }

    fn step(&mut self, disk: &mut Disk, tracks: &[*mut u8; 2], most: usize, wait: bool) -> Result<bool, Trouble> {
        let here = self.until - self.from;
        let last = self.asked == 0;
        if here >= OVER || last || (self.raw && here > 0) {
            // SAFETY: what has come, and the place that the caller of `begin` gave.
            let (from, to) = unsafe {
                let from = core::slice::from_raw_parts(tracks[self.now].add(self.from), here.min(most));
                (from, core::slice::from_raw_parts_mut(self.to, self.size))
            };
            let end = last && from.len() == here;
            let used = if self.raw {
                let to = to.get_mut(self.done..self.done + from.len()).ok_or(Trouble::Broken)?;
                to.copy_from_slice(from);
                self.done += from.len();
                from.len()
            } else {
                self.unpack.feed(from, to, end).ok_or(Trouble::Broken)?
            };
            self.from += used;
            return Ok(end);
        }
        if !wait && self.came.is_none() && !disk.done() {
            return Ok(false);
        }
        let next = tracks[1 - self.now];
        let asked = core::mem::take(&mut self.asked);
        if self.came.take().unwrap_or_else(|| disk.end()).is_err() {
            // SAFETY: the same place again.
            let to = unsafe { next.add(OVER) };
            read_well(disk, self.at - asked, to, asked).map_err(|f| match f {
                Fault::NoDisk => Trouble::Disk(self.part.disk),
                _ => Trouble::Broken,
            })?;
        }
        // What did not make a whole piece goes in front of the next one.
        // SAFETY: less than `OVER` bytes, before the place where the drive has written.
        unsafe { next.add(OVER - here).copy_from_nonoverlapping(tracks[self.now].add(self.from), here) }
        (self.from, self.until) = (OVER - here, OVER + self.comes);
        self.now = 1 - self.now;
        self.ask(disk, tracks);
        Ok(false)
    }
}

/// Tracks that the device of AROS keeps (`TD_TRACKCACHE_SLOTS`, since July 2026).
const KEPT: usize = 4;
/// After a change of the disk: makes the device forget the tracks of the one before. The device of AROS keeps the last four and drops
/// them neither for a new disk nor for `CLEAR`, so that the new disk would be read from the old one. A track that is read pushes out
/// the one that was used longest ago. Of the first four here some may still be kept ones, the next four can not be: then none is left.
/// The list's own track, 0, is not among them.
fn fresh(disk: &mut Disk, read: &mut [u8]) -> Result<(), Fault> {
    for track in 1..=2 * KEPT {
        disk.read(track * (TRACK / SECTOR), &mut read[..SECTOR])?;
    }
    Ok(())
}

/// Which disk of the game with this stamp is in the drive: `None` if it is not one of them.
pub(crate) fn which<K: Kind>(disk: &mut Disk, read: &mut [u8], stamp: u32) -> Result<Option<u8>, Fault> {
    let got = disk.read(LIST_AT, &mut read[..SECTOR]);
    see(
        3,
        match got {
            Ok(()) => 0,
            Err(Fault::NoDisk) => 1,
            Err(Fault::Protected) => 2,
            Err(_) => 3,
        },
    );
    got?;
    // The head is enough here, and that of the other machine has the same number and stamp.
    let head = List::head_of::<K>(read);
    see(4, head.map_or(0xFFFF, |h| h.disk as u16 | (h.disks as u16) << 8));
    see(5, head.map_or(0xFFFF, |h| h.stamp as u16));
    see(6, stamp as u16);
    Ok(head.filter(|h| h.stamp == stamp).map(|h| h.disk))
}

/// What the program saw of the disk, for tests in an emulator.
/// 0 the disk asked for, 1 the changes of the drive, 2 whether a disk is there (2: taken as known), 3 the read of the list (0 good,
/// 1 no disk, 2 protected, 3 other), 4 the disk and disks of the head read (0xFFFF: no head), 5 its stamp, 6 the stamp of the game,
/// 7 the disk of this game that was seen last, 8 how often `look` was asked, 9 whether `CLEAR` was refused. Low 16 bits only.
pub const SEEN_LEN: usize = 12;
static SEEN: [AtomicU16; SEEN_LEN] = [const { AtomicU16::new(0) }; SEEN_LEN];
fn see(at: usize, value: u16) {
    SEEN[at].store(value, Ordering::Relaxed);
}
pub fn seen(at: usize) -> u16 {
    SEEN[at].load(Ordering::Relaxed)
}

/// Three tries: a disk is an old thing.
fn read_well(disk: &mut Disk, sector: usize, to: *mut u8, sectors: usize) -> Result<(), Fault> {
    // SAFETY: the callers give memory of that size.
    let to = unsafe { core::slice::from_raw_parts_mut(to, sectors * SECTOR) };
    let mut last = Ok(());
    for _ in 0..3 {
        last = disk.read(sector, to);
        if last.is_ok() {
            break;
        }
    }
    last
}
