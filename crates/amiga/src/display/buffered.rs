//! Intuition owns the screen and swaps its two native planar bitmaps.

use super::planar;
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

    pub(super) fn show(&mut self, pixels: &[u8], width: usize, colors: Option<&[u32]>) -> bool {
        unsafe {
            receive(self.safe, &mut self.safe_pending);
            let buffer = self.buffers[self.back];
            let map = (*buffer).bitmap;
            let stride = (*map).bytes_per_row as usize;
            let planes = (*map).planes;
            WaitBlit();
            for (y, row) in pixels.chunks_exact(width).enumerate() {
                let offset = (self.top + y) * stride + self.left / 8;
                for (x, group) in row.as_chunks::<32>().0.iter().enumerate() {
                    let bits = planar::planes(group);
                    for (plane, bits) in planes.into_iter().zip(bits) {
                        plane.add(offset + x * 4).cast::<u32>().write_volatile(bits.to_be());
                    }
                }
            }

            receive(self.displayed, &mut self.displayed_pending);
            let viewport = &raw mut (*self.screen).view_port;
            if colors.is_some() {
                // The old field has already read its bitplane pointers and palette.
                // Update both for the next field when the palette changes.
                WaitBOVP(viewport);
            }
            if ChangeScreenBuffer(self.screen, buffer) == 0 {
                return false;
            }
            if let Some(colors) = colors {
                LoadRGB32(viewport.cast(), colors.as_ptr());
            }
            self.back ^= 1;
            self.safe_pending = true;
            self.displayed_pending = true;
            true
        }
    }

    pub(super) fn wait(&mut self) {
        unsafe {
            receive(self.safe, &mut self.safe_pending);
            receive(self.displayed, &mut self.displayed_pending);
        }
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
