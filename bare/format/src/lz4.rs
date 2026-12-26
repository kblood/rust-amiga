//! LZ4 blocks, the public format, as `lz4_flex` writes them: no frame, no check sum. The length is in the list of parts.

/// So many bytes at most are left over from a piece that was given to [`Unpack::feed`].
pub const OVER: usize = 512;

/// Unpacks a block that comes in pieces.
#[derive(Default)]
pub struct Unpack {
    /// Bytes that are done.
    done: usize,
    token: u8,
    /// Letters of this token that are still to come. None: the next byte is a token.
    letters: Option<usize>,
}

impl Unpack {
    pub const fn new() -> Unpack {
        Unpack { done: 0, token: 0, letters: None }
    }

    /// Unpacks what it can of `from` and tells how many bytes it took; the rest, fewer than [`OVER`], must come again before the
    /// next piece. `last`: nothing more will come. None: the block is damaged or does not have the length of `to`.
    pub fn feed(&mut self, from: &[u8], to: &mut [u8], last: bool) -> Option<usize> {
        // A length of 15 goes on in further bytes until one is not 255.
        let more = |i: &mut usize, half: u8| {
            let mut n = half as usize;
            if n == 15 {
                loop {
                    let b = *from.get(*i)? as usize;
                    *i += 1;
                    n += b;
                    if b != 255 {
                        break;
                    }
                }
            }
            Some(n)
        };
        let mut i = 0;
        loop {
            let left = if let Some(left) = self.letters {
                left
            } else {
                if from.len() - i < OVER && !last {
                    return Some(i);
                }
                self.token = *from.get(i)?;
                i += 1;
                more(&mut i, self.token >> 4)?
            };
            let count = left.min(from.len() - i);
            to.get_mut(self.done..self.done + count)?.copy_from_slice(&from[i..i + count]);
            (i, self.done) = (i + count, self.done + count);
            self.letters = Some(left - count);
            if last && i == from.len() {
                return (count == left && self.done == to.len()).then_some(i);
            }
            if count < left || (from.len() - i < OVER && !last) {
                return Some(i);
            }
            let back = *from.get(i)? as usize | (*from.get(i + 1)? as usize) << 8;
            i += 2;
            let count = more(&mut i, self.token & 15)? + 4;
            if back == 0 || back > self.done || count > to.len() - self.done {
                return None;
            }
            // SAFETY: both ends were compared with the length above. The two may overlap: that repeats what was just written.
            unsafe {
                let mut t = to.as_mut_ptr().add(self.done);
                let mut f = t.sub(back);
                for _ in 0..count {
                    *t = *f;
                    t = t.add(1);
                    f = f.add(1);
                }
            }
            self.done += count;
            self.letters = None;
        }
    }
}

/// Unpacks a whole block. False: the block is damaged or does not have the length of `to`.
pub fn unpack(from: &[u8], to: &mut [u8]) -> bool {
    Unpack::new().feed(from, to, true).is_some()
}
