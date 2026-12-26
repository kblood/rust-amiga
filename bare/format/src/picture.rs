//! Pictures of the screen: rows of all planes one after another, plane 0 of row 0, plane 1 of row 0, ... On the disk the five planes
//! that both machines have are one part, with the rows of the A500, and the three of the A1200 are another.

use crate::{Machine, SHARED};

/// Puts the two parts of a picture together for the screen of the A1200, whose rows are longer. False: a part is too short.
pub fn join(shared: &[u8], finer: &[u8], width: usize, high: usize, to: &mut [u8]) -> bool {
    let (row, long) = (Machine::A500.row(width), Machine::Aga.row(width));
    let more = Machine::Aga.finer();
    if shared.len() < row * SHARED * high || finer.len() < row * more * high || to.len() < Machine::Aga.picture(width, high) {
        return false;
    }
    let mut to = to.chunks_exact_mut(long);
    for (a, b) in shared.chunks_exact(row * SHARED).zip(finer.chunks_exact(row * more)) {
        for (from, to) in a.chunks_exact(row).chain(b.chunks_exact(row)).zip(&mut to) {
            to[..row].copy_from_slice(from);
            to[row..].fill(0);
        }
    }
    true
}
