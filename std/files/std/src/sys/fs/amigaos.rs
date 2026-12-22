//! Files through dos.library: names up to 107 characters, sizes up to 2 GB, one time stamp.
use crate::ffi::OsString;
use crate::fmt;
use crate::fs::TryLockError;
use crate::io::{self, BorrowedCursor, IoSlice, IoSliceMut, SeekFrom};
use crate::path::{Path, PathBuf};
pub use crate::sys::fs::common::{Dir, ExtraHomeDirs, ExtraMediaDirs, remove_dir_all};
use crate::sys::pal::rt::clock;
use crate::sys::pal::rt::os::{self, FileInfo};
use crate::sys::pal::rt::own::Handle;
use crate::sys::pal::{cvt, from_latin1, last_error};
use crate::sys::path::native;
use crate::sys::paths::name_of;
use crate::sys::time::SystemTime;
use crate::sys::unsupported;

/// A set bit forbids it.
const NO_WRITE: u32 = 1 << 2;
const NO_DELETE: u32 = 1 << 0;

/// Dropping it closes the file.
pub struct File {
    handle: Handle,
    read: bool,
    write: bool,
    append: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct FileAttr {
    size: u32,
    dir: bool,
    protection: u32,
    modified: SystemTime,
}

pub struct ReadDir {
    dir: PathBuf,
    lock: Handle,
    info: Box<FileInfo>,
    done: bool,
}

pub struct DirEntry {
    dir: PathBuf,
    name: OsString,
    attr: FileAttr,
}

#[derive(Clone, Debug, Default)]
pub struct OpenOptions {
    read: bool,
    write: bool,
    append: bool,
    truncate: bool,
    create: bool,
    create_new: bool,
    pub(super) nofollow: bool,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct FileTimes {
    modified: Option<SystemTime>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FilePermissions {
    bits: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FileType {
    dir: bool,
}

#[derive(Debug)]
pub struct DirBuilder {}

impl FileAttr {
    fn new(i: &FileInfo) -> FileAttr {
        FileAttr {
            size: i.size as u32,
            dir: i.is_dir(),
            protection: i.protection as u32,
            modified: SystemTime::from_date(&i.date),
        }
    }
    pub fn size(&self) -> u64 {
        if self.dir { 0 } else { self.size as u64 }
    }
    pub fn perm(&self) -> FilePermissions {
        FilePermissions { bits: self.protection }
    }
    pub fn file_type(&self) -> FileType {
        FileType { dir: self.dir }
    }
    pub fn modified(&self) -> io::Result<SystemTime> {
        Ok(self.modified)
    }
    pub fn accessed(&self) -> io::Result<SystemTime> {
        unsupported()
    }
    pub fn created(&self) -> io::Result<SystemTime> {
        unsupported()
    }
}

impl FilePermissions {
    pub fn readonly(&self) -> bool {
        self.bits & NO_WRITE != 0
    }
    pub fn set_readonly(&mut self, readonly: bool) {
        self.bits = if readonly { self.bits | NO_WRITE | NO_DELETE } else { self.bits & !(NO_WRITE | NO_DELETE) };
    }
}

impl FileTimes {
    pub fn set_accessed(&mut self, _t: SystemTime) {}
    pub fn set_modified(&mut self, t: SystemTime) {
        self.modified = Some(t);
    }
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.dir
    }
    pub fn is_file(&self) -> bool {
        !self.dir
    }
    pub fn is_symlink(&self) -> bool {
        false
    }
}

impl ReadDir {
    pub fn dir(&self) -> io::Result<Dir> {
        unsupported()
    }
}

impl fmt::Debug for ReadDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.dir.fmt(f)
    }
}

impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;

    fn next(&mut self) -> Option<io::Result<DirEntry>> {
        if self.done {
            return None;
        }
        if unsafe { os::ExNext(self.lock.ptr, &mut *self.info) } == 0 {
            self.done = true;
            let e = last_error();
            return (e.raw_os_error() != Some(os::ERROR_NO_MORE_ENTRIES)).then_some(Err(e));
        }
        let name = from_latin1(self.info.name());
        Some(Ok(DirEntry { dir: self.dir.clone(), name, attr: FileAttr::new(&self.info) }))
    }
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        // `join` would write "Work:/name".
        if self.dir.as_os_str().as_encoded_bytes().ends_with(b":") {
            let mut p = self.dir.clone().into_os_string();
            p.push(&self.name);
            return p.into();
        }
        self.dir.join(&self.name)
    }
    pub fn file_name(&self) -> OsString {
        self.name.clone()
    }
    pub fn metadata(&self) -> io::Result<FileAttr> {
        Ok(self.attr)
    }
    pub fn file_type(&self) -> io::Result<FileType> {
        Ok(self.attr.file_type())
    }
}

impl OpenOptions {
    pub fn new() -> OpenOptions {
        OpenOptions::default()
    }
    pub fn read(&mut self, read: bool) {
        self.read = read;
    }
    pub fn write(&mut self, write: bool) {
        self.write = write;
    }
    pub fn append(&mut self, append: bool) {
        self.append = append;
    }
    pub fn truncate(&mut self, truncate: bool) {
        self.truncate = truncate;
    }
    pub fn create(&mut self, create: bool) {
        self.create = create;
    }
    pub fn create_new(&mut self, create_new: bool) {
        self.create_new = create_new;
    }
    pub fn nofollow(&mut self, nofollow: bool) {
        self.nofollow = nofollow;
    }
}

fn invalid(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, what)
}

impl File {
    pub fn open(path: &Path, opts: &OpenOptions) -> io::Result<File> {
        let write = opts.write || opts.append;
        if !(opts.read || write)
            || (!write && (opts.create || opts.create_new || opts.truncate))
            || (opts.append && opts.truncate && !opts.create_new)
        {
            return Err(invalid("invalid combination of open options"));
        }
        let name = native(path)?;
        let there = stat(path);
        if there.as_ref().is_ok_and(|a| a.dir) {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        if opts.create_new && there.is_ok() {
            return Err(io::Error::from_raw_os_error(os::ERROR_OBJECT_EXISTS));
        }
        // The file system checks this bit only for some calls.
        if write && there.as_ref().is_ok_and(|a| a.protection & NO_WRITE != 0) {
            return Err(io::Error::from_raw_os_error(223));
        }
        let new = there.is_err();
        let mode = if (opts.create || opts.create_new) && (new || opts.truncate) {
            os::MODE_NEWFILE
        } else {
            os::MODE_OLDFILE
        };
        let ptr = unsafe { os::Open(name.as_ptr(), mode) };
        let handle = Handle::file(ptr).map_err(io::Error::from_raw_os_error)?;
        let file = File { handle, read: opts.read, write, append: opts.append };
        if opts.truncate && mode == os::MODE_OLDFILE {
            file.truncate(0)?;
        }
        Ok(file)
    }

    pub fn file_attr(&self) -> io::Result<FileAttr> {
        let mut info = FileInfo::EMPTY;
        cvt(unsafe { os::ExamineFH(self.handle.ptr, &mut info) })?;
        let mut attr = FileAttr::new(&info);
        // Some file systems tell the size only after closing.
        if let Ok(here) = self.tell() {
            attr.size = self.seek(SeekFrom::End(0))? as u32;
            self.seek(SeekFrom::Start(here))?;
        }
        Ok(attr)
    }

    // dos.library hands everything to the file system at once.
    pub fn fsync(&self) -> io::Result<()> {
        Ok(())
    }
    pub fn datasync(&self) -> io::Result<()> {
        Ok(())
    }

    pub fn lock(&self) -> io::Result<()> {
        unsupported()
    }
    pub fn lock_shared(&self) -> io::Result<()> {
        unsupported()
    }
    pub fn try_lock(&self) -> Result<(), TryLockError> {
        Err(TryLockError::Error(io::Error::UNSUPPORTED_PLATFORM))
    }
    pub fn try_lock_shared(&self) -> Result<(), TryLockError> {
        Err(TryLockError::Error(io::Error::UNSUPPORTED_PLATFORM))
    }
    pub fn unlock(&self) -> io::Result<()> {
        unsupported()
    }

    pub fn truncate(&self, size: u64) -> io::Result<()> {
        if !self.write {
            return Err(invalid("the file is open for reading only"));
        }
        let size = i32::try_from(size).map_err(|_| invalid("files end at 2 GB"))?;
        let here = self.tell()?;
        let done = unsafe { os::SetFileSize(self.handle.ptr, size, os::OFFSET_BEGINNING) };
        let error = last_error();
        // Some file systems (MiSTer's shared folder) cannot do it and answer 0 instead of -1.
        if done == -1 || self.seek(SeekFrom::End(0))? != size as u64 {
            self.seek(SeekFrom::Start(here))?;
            return Err(if error.raw_os_error() == Some(0) { io::ErrorKind::Unsupported.into() } else { error });
        }
        self.seek(SeekFrom::Start(here.min(size as u64))).map(drop)
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.read {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let n = unsafe { os::Read(self.handle.ptr, buf.as_mut_ptr(), buf.len().min(1 << 30) as i32) };
        usize::try_from(n).map_err(|_| last_error())
    }
    pub fn read_vectored(&self, bufs: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        io::default_read_vectored(|b| self.read(b), bufs)
    }
    pub fn is_read_vectored(&self) -> bool {
        false
    }
    pub fn read_buf(&self, cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        io::default_read_buf(|b| self.read(b), cursor)
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        if !self.write {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if buf.is_empty() {
            return Ok(0);
        }
        if self.append {
            self.seek(SeekFrom::End(0))?;
        }
        let n = unsafe { os::Write(self.handle.ptr, buf.as_ptr(), buf.len().min(1 << 30) as i32) };
        usize::try_from(n).map_err(|_| last_error())
    }
    pub fn write_vectored(&self, bufs: &[IoSlice<'_>]) -> io::Result<usize> {
        io::default_write_vectored(|b| self.write(b), bufs)
    }
    pub fn is_write_vectored(&self) -> bool {
        false
    }
    pub fn flush(&self) -> io::Result<()> {
        Ok(())
    }

    /// Going beyond the end is an error, unlike on Unix.
    pub fn seek(&self, pos: SeekFrom) -> io::Result<u64> {
        let (offset, mode) = match pos {
            SeekFrom::Start(n) => (n as i64, os::OFFSET_BEGINNING),
            SeekFrom::Current(n) => (n, os::OFFSET_CURRENT),
            SeekFrom::End(n) => (n, os::OFFSET_END),
        };
        let offset = i32::try_from(offset).map_err(|_| invalid("files end at 2 GB"))?;
        // Seek gives the old position.
        let old = unsafe { os::Seek(self.handle.ptr, offset, mode) };
        if old == -1 {
            return Err(last_error());
        }
        match pos {
            SeekFrom::Start(n) => Ok(n),
            SeekFrom::Current(n) => Ok((old as i64 + n) as u64),
            SeekFrom::End(_) => self.tell(),
        }
    }
    pub fn size(&self) -> Option<io::Result<u64>> {
        None
    }
    pub fn tell(&self) -> io::Result<u64> {
        self.seek(SeekFrom::Current(0))
    }

    /// A second handle would have a position of its own.
    pub fn duplicate(&self) -> io::Result<File> {
        unsupported()
    }
    pub fn set_permissions(&self, _perm: FilePermissions) -> io::Result<()> {
        unsupported()
    }
    pub fn set_times(&self, _times: FileTimes) -> io::Result<()> {
        unsupported()
    }
}

impl fmt::Debug for File {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("File").field("handle", &self.handle.ptr).finish()
    }
}

impl DirBuilder {
    pub fn new() -> DirBuilder {
        DirBuilder {}
    }
    pub fn mkdir(&self, p: &Path) -> io::Result<()> {
        // MiSTer's shared folder reports success for a directory that is there already.
        if stat(p).is_ok() {
            return Err(io::Error::from_raw_os_error(os::ERROR_OBJECT_EXISTS));
        }
        let lock = unsafe { os::CreateDir(native(p)?.as_ptr()) };
        if lock == 0 {
            let e = last_error();
            // Some file systems say "object in use" for a directory that is there.
            return Err(if stat(p).is_ok() { io::Error::from_raw_os_error(os::ERROR_OBJECT_EXISTS) } else { e });
        }
        unsafe { os::UnLock(lock) };
        Ok(())
    }
}

fn lock(p: &Path) -> io::Result<Handle> {
    let name = native(p)?;
    Handle::lock(unsafe { os::Lock(name.as_ptr(), os::SHARED_LOCK) }).map_err(io::Error::from_raw_os_error)
}

pub fn readdir(p: &Path) -> io::Result<ReadDir> {
    let lock = lock(p)?;
    let mut info = Box::new(FileInfo::EMPTY);
    cvt(unsafe { os::Examine(lock.ptr, &mut *info) })?;
    if !info.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    Ok(ReadDir { dir: p.to_path_buf(), lock, info, done: false })
}

pub fn unlink(p: &Path) -> io::Result<()> {
    if stat(p)?.dir {
        return Err(io::ErrorKind::IsADirectory.into());
    }
    cvt(unsafe { os::DeleteFile(native(p)?.as_ptr()) }).map(drop)
}

/// Replaces the target, as on other systems. AmigaOS itself refuses, so the old file goes first.
pub fn copy(from: &Path, to: &Path) -> io::Result<u64> {
    let mut reader = crate::fs::File::open(from)?;
    let mut writer = crate::fs::File::create(to)?;
    let n = io::copy(&mut reader, &mut writer)?;
    drop(writer);
    // AmigaOS sets them by name and only when the file is closed.
    set_perm(to, stat(from)?.perm())?;
    Ok(n)
}

/// Rename() of AmigaOS does not replace a file. The old one steps aside and comes back if the
/// renaming fails.
pub fn rename(old: &Path, new: &Path) -> io::Result<()> {
    let Err(e) = rename_noreplace(old, new) else { return Ok(()) };
    if stat(old).is_err() || !stat(new).is_ok_and(|n| !n.dir) {
        return Err(e);
    }
    // In the same directory; "Work:name" has no "/" in it.
    let name = new.as_os_str().as_encoded_bytes();
    let n = name.iter().rposition(|c| matches!(c, b'/' | b':')).map_or(0, |n| n + 1);
    let mut aside = String::from_utf8_lossy(&name[..n]).into_owned();
    aside.push_str(&format!("~{:08x}.old", clock::eclock().0 as u32));
    let aside = PathBuf::from(aside);
    if rename_noreplace(new, &aside).is_err() {
        return Err(e);
    }
    let result = rename_noreplace(old, new);
    let _ = match result {
        Ok(()) => unlink(&aside),
        Err(_) => rename_noreplace(&aside, new),
    };
    result
}

pub fn rename_noreplace(old: &Path, new: &Path) -> io::Result<()> {
    let (a, b) = (native(old)?, native(new)?);
    cvt(unsafe { os::Rename(a.as_ptr(), b.as_ptr()) }).map(drop)
}

pub fn set_perm(p: &Path, perm: FilePermissions) -> io::Result<()> {
    cvt(unsafe { os::SetProtection(native(p)?.as_ptr(), perm.bits) }).map(drop)
}
pub fn set_perm_nofollow(p: &Path, perm: FilePermissions) -> io::Result<()> {
    set_perm(p, perm)
}
pub fn set_times(p: &Path, times: FileTimes) -> io::Result<()> {
    let Some(t) = times.modified else { return Ok(()) };
    cvt(unsafe { os::SetFileDate(native(p)?.as_ptr(), &t.to_date()) }).map(drop)
}
pub fn set_times_nofollow(p: &Path, times: FileTimes) -> io::Result<()> {
    set_times(p, times)
}

pub fn exists(p: &Path) -> io::Result<bool> {
    match stat(p) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub fn rmdir(p: &Path) -> io::Result<()> {
    if !stat(p)?.dir {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    cvt(unsafe { os::DeleteFile(native(p)?.as_ptr()) }).map(drop)
}

// AmigaOS has links, but few file systems can do them well.
pub fn readlink(_p: &Path) -> io::Result<PathBuf> {
    unsupported()
}
pub fn symlink(_original: &Path, _link: &Path) -> io::Result<()> {
    unsupported()
}
pub fn link(_src: &Path, _dst: &Path) -> io::Result<()> {
    unsupported()
}

pub fn stat(p: &Path) -> io::Result<FileAttr> {
    let lock = lock(p)?;
    let mut info = FileInfo::EMPTY;
    cvt(unsafe { os::Examine(lock.ptr, &mut info) })?;
    Ok(FileAttr::new(&info))
}
pub fn lstat(p: &Path) -> io::Result<FileAttr> {
    stat(p)
}

pub fn canonicalize(p: &Path) -> io::Result<PathBuf> {
    name_of(lock(p)?.ptr)
}
