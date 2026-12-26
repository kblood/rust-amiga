//! Intuition owns the screen and swaps its two native planar bitmaps.

use super::{IndexedTiming, planar};
use alloc::vec::Vec;
use crate::intuition::*;
use crate::rt::os::{CreateMsgPort, DeleteMsgPort, GetMsg, MsgPort, WaitPort};
use core::mem::align_of;
use core::ptr::null_mut;

pub(super) struct Buffered {
    screen: *mut Screen,
    buffers: [*mut ScreenBuffer; 2],
    back: usize,
    safe: *mut MsgPort,
    displayed: *mut MsgPort,
    safe_pending: bool,
    displayed_pending: bool,
    left: usize,
    top: usize,
    shadows: [Vec<u8>; 2],
    valid: [bool; 2],
    pub(super) doubled_rows: core::ops::Range<usize>,
    /// Rows from the start of this range on, taken two by two, show the same picture.
    pub(super) paired_rows: core::ops::Range<usize>,
    /// What `paired_rows` was when each bitmap was last written.
    paired_before: [core::ops::Range<usize>; 2],
}

impl Buffered {
    pub(super) unsafe fn new(screen: *mut Screen, left: usize, top: usize, width: usize, height: usize) -> Option<Self> {
        if width == 0 || !width.is_multiple_of(32) || !left.is_multiple_of(32) || height == 0 {
            return None;
        }
        let valid = |map: *mut BitMap| {
            !map.is_null()
                && GetBitMapAttr(map.cast(), BMA_FLAGS) & BMF_STANDARD != 0
                && GetBitMapAttr(map.cast(), BMA_WIDTH) as usize >= left + width
                && ((*map).rows as usize) >= top + height
                && ((*map).bytes_per_row as usize).is_multiple_of(align_of::<u32>())
                && (*map).planes.iter().all(|p| !p.is_null() && p.addr().is_multiple_of(align_of::<u32>()))
        };
        if !valid((*screen).raster.bitmap.cast()) {
            return None;
        }
        let length = width.checked_mul(height)?;
        let mut shadows = [Vec::new(), Vec::new()];
        for shadow in &mut shadows {
            shadow.try_reserve_exact(length).ok()?;
            shadow.resize(length, 0);
        }
        let mut this = Self {
            screen,
            buffers: [null_mut(); 2],
            back: 1,
            safe: CreateMsgPort(),
            displayed: CreateMsgPort(),
            safe_pending: false,
            displayed_pending: false,
            left,
            top,
            shadows,
            valid: [false; 2],
            doubled_rows: 0..0,
            paired_rows: 0..0,
            paired_before: [0..0, 0..0],
        };
        if this.safe.is_null() || this.displayed.is_null() {
            return None;
        }
        for (buffer, flags) in this.buffers.iter_mut().zip([SB_SCREEN_BITMAP, SB_COPY_BITMAP]) {
            *buffer = AllocScreenBuffer(screen, null_mut(), flags);
            if buffer.is_null() || !valid((**buffer).bitmap) {
                return None;
            }
            let info = (**buffer).info;
            (*info).safe.reply_port = this.safe;
            (*info).displayed.reply_port = this.displayed;
        }
        Some(this)
    }

    pub(super) fn show(&mut self, pixels: &[u8], width: usize, colors: Option<&[u32]>, clock: Option<fn() -> u32>) -> (bool, Option<IndexedTiming>) {
        unsafe {
            let start = clock.map(|now| now());
            receive(self.safe, &mut self.safe_pending);
            let buffer = self.buffers[self.back];
            let map = (*buffer).bitmap;
            let stride = (*map).bytes_per_row as usize;
            let planes = (*map).planes;
            WaitBlit();
            let first = self.top * stride + self.left / 8;
            let valid = self.valid[self.back];
            let shadow = &mut self.shadows[self.back];
            let before = clock.map(|now| now());
            // Pairs that were not pairs before may still differ in the second row.
            let repaired = self.paired_before[self.back] != self.paired_rows;
            self.paired_before[self.back] = self.paired_rows.clone();
            let mut y = 0;
            while y * width < pixels.len() {
                // The second row of a pair is written together with the first.
                let paired = self.paired_rows.contains(&y)
                    && self.paired_rows.contains(&(y + 1))
                    && (y - self.paired_rows.start).is_multiple_of(2);
                let row = y * width..(y + 1) * width;
                let rows = planar::Rows {
                    planes: planes.map(|plane| plane.add(first + y * stride)),
                    twin: if paired { stride } else { 0 },
                };
                // A pair whose second row holds something else, from before it was one, is written anew.
                let stale = paired && repaired && shadow[row.clone()] != shadow[row.end..row.end + width];
                planar::line(&pixels[row.clone()], &mut shadow[row.clone()], &rows, self.doubled_rows.contains(&y), !valid || stale);
                if paired {
                    shadow.copy_within(row.clone(), row.end);
                }
                y += if paired { 2 } else { 1 };
            }
            // Conversion and the writes to Chip RAM go together.
            let mut timing = if let (Some(now), Some(start), Some(before)) = (clock, start, before) {
                Some(IndexedTiming { convert: now().wrapping_sub(before), write: 0, safe: before.wrapping_sub(start), swap: 0 })
            } else {
                None
            };
            // These bits already belong to this bitmap even if its swap must be retried.
            self.valid[self.back] = true;

            let swap = clock.map(|now| now());
            receive(self.displayed, &mut self.displayed_pending);
            let viewport = &raw mut (*self.screen).view_port;
            if colors.is_some() {
                // The old field has already read its bitplane pointers and palette.
                // Update both for the next field when the palette changes.
                WaitBOVP(viewport);
            }
            if ChangeScreenBuffer(self.screen, buffer) == 0 {
                return (false, timing);
            }
            if let Some(colors) = colors {
                LoadRGB32(viewport.cast(), colors.as_ptr());
            }
            self.back ^= 1;
            self.safe_pending = true;
            self.displayed_pending = true;
            if let (Some(timing), Some(now), Some(swap)) = (&mut timing, clock, swap) {
                timing.swap = now().wrapping_sub(swap);
            }
            (true, timing)
        }
    }

    pub(super) fn wait(&mut self) {
        unsafe {
            receive(self.safe, &mut self.safe_pending);
            receive(self.displayed, &mut self.displayed_pending);
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.valid = [false; 2];
    }
}

unsafe fn receive(port: *mut MsgPort, pending: &mut bool) {
    if *pending {
        WaitPort(port);
        GetMsg(port);
        *pending = false;
    }
}

impl Drop for Buffered {
    fn drop(&mut self) {
        self.wait();
        unsafe {
            if self.buffers.iter().any(|buffer| !buffer.is_null()) {
                WaitBlit();
            }
            for buffer in self.buffers {
                FreeScreenBuffer(self.screen, buffer);
            }
            for port in [self.safe, self.displayed] {
                if !port.is_null() {
                    DeleteMsgPort(port);
                }
            }
        }
    }
}
