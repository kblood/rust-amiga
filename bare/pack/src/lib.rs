//! Runs on the PC: what [`amiga_bare_format`] describes, written. Programs and parts to boot disks ([`adf`]) and hard disk images
//! ([`ofs`], [`hdf`], [`hunk`]), recordings to samples ([`samples`]), and notes to music ([`notes`]).

pub mod adf;
pub mod elf;
pub mod hdf;
pub mod hunk;
pub mod notes;
pub mod ofs;
pub mod samples;

use amiga_bare_format::Machine;
use std::error::Error;

pub type Res<T> = Result<T, Box<dyn Error>>;

/// A part before it goes to the disk. `K`: the game's own kinds, see [`amiga_bare_format::disk::Kind`].
#[derive(Clone, Debug)]
pub struct Made<K> {
    pub kind: K,
    pub id: u8,
    pub sub: u8,
    /// For people.
    pub name: String,
    pub bytes: Vec<u8>,
    /// None: both machines have it.
    pub only: Option<Machine>,
}

/// What one machine has of it, in the same order.
pub fn of<K: Clone>(parts: &[Made<K>], machine: Machine) -> Vec<Made<K>> {
    parts.iter().filter(|p| p.only.is_none_or(|m| m == machine)).cloned().collect()
}

/// A picture as bitplanes, see [`amiga_bare_format::picture`]: `row` bytes for a row of a plane, `number` the colour of a dot.
pub fn planar(w: usize, h: usize, planes: usize, row: usize, number: impl Fn(usize, usize) -> u8) -> Vec<u8> {
    let mut out = vec![0; row * planes * h];
    for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
        let c = number(x, y);
        for p in (0..planes).filter(|p| c >> p & 1 != 0) {
            out[(y * planes + p) * row + x / 8] |= 0x80 >> (x % 8);
        }
    }
    out
}
