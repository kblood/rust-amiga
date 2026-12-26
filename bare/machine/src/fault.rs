/// What can go wrong with a disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    NoDisk,
    Protected,
    /// Not one of ours, or not the one that was asked for.
    WrongDisk,
    /// Anything else, with the number of the device.
    Broken(i8),
}
