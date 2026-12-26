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
    measured_planes: Vec<(usize, [u32; 8])>,
    pub(super) doubled_rows: core::ops::Range<usize>,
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
            measured_planes: Vec::new(),
            doubled_rows: 0..0,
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
            let convert = |y, group: &[u8; 32]| {
                if self.doubled_rows.contains(&y) { planar::doubled_planes(group) } else { planar::planes(group) }
            };
            let mut timing = if let (Some(now), Some(start)) = (clock, start) {
                self.measured_planes.clear();
                let before = now();
                planar::changed(pixels, shadow, width, valid, |x, y, group| {
                    self.measured_planes.push((first + y * stride + x * 4, convert(y, group)));
                });
                let after = now();
                for &(offset, bits) in &self.measured_planes {
                    write(planes, offset, bits);
                }
                Some(IndexedTiming {
                    convert: after.wrapping_sub(before), write: now().wrapping_sub(after),
                    safe: before.wrapping_sub(start), swap: 0,
                })
            } else {
                planar::changed(pixels, shadow, width, valid, |x, y, group| {
                    write(planes, first + y * stride + x * 4, convert(y, group));
                });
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

#[inline]
unsafe fn write(planes: [*mut u8; 8], offset: usize, bits: [u32; 8]) {
    for (plane, bits) in planes.into_iter().zip(bits) {
        plane.add(offset).cast::<u32>().write_volatile(bits.to_be());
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
