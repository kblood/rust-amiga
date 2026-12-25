//! Calls to intuition, graphics, cybergraphics, keymap and lowlevel.library, as far as `display`
//! needs them. Names, offsets, registers and numbers are those of the public documentation.
#![allow(non_snake_case, non_upper_case_globals, clippy::too_many_arguments, clashing_extern_declarations)]
use crate::rt::os::*;
use core::ffi::c_void;

pub static INTUITION: Base = Base::new();
pub static GRAPHICS: Base = Base::new();
pub static CYBERGRAPHICS: Base = Base::new();
pub static KEYMAP: Base = Base::new();
pub static LOWLEVEL: Base = Base::new();

library! { [INTUITION.get()]
    pub fn ClearPointer(window: *mut Window = "a0") = -60;
    pub fn CloseScreen(screen: *mut Screen = "a0") -> i32 = -66;
    pub fn CloseWindow(window: *mut Window = "a0") = -72;
    pub fn ModifyIDCMP(window: *mut Window = "a0", flags: u32 = "d0") -> i32 = -150;
    pub fn SetPointer(window: *mut Window = "a0", image: *const u16 = "a1", height: i32 = "d0", width: i32 = "d1", x: i32 = "d2", y: i32 = "d3") = -270;
    pub fn SetWindowTitles(window: *mut Window = "a0", title: Str = "a1", screen_title: Str = "a2") = -276;
    pub fn LockPubScreen(name: Str = "a0") -> *mut Screen = -510;
    pub fn UnlockPubScreen(name: Str = "a0", screen: *mut Screen = "a1") = -516;
    pub fn OpenWindowTagList(new: *mut c_void = "a0", tags: *const Tag = "a1") -> *mut Window = -606;
    pub fn OpenScreenTagList(new: *mut c_void = "a0", tags: *const Tag = "a1") -> *mut Screen = -612;
    pub fn AllocScreenBuffer(screen: *mut Screen = "a0", bitmap: *mut BitMap = "a1", flags: u32 = "d0") -> *mut ScreenBuffer = -768;
    pub fn FreeScreenBuffer(screen: *mut Screen = "a0", buffer: *mut ScreenBuffer = "a1") = -774;
    pub fn ChangeScreenBuffer(screen: *mut Screen = "a0", buffer: *mut ScreenBuffer = "a1") -> u32 = -780;
}

library! { [GRAPHICS.get()]
    pub fn WaitBlit() = -228;
    pub fn WaitTOF() = -270;
    pub fn WaitBOVP(port: *mut ViewPort = "a0") = -402;
    pub fn ObtainBestPenA(map: *mut c_void = "a0", red: u32 = "d1", green: u32 = "d2", blue: u32 = "d3", tags: *const Tag = "a1") -> i32 = -840;
    pub fn NextDisplayInfo(last: u32 = "d0") -> u32 = -732;
    pub fn LoadRGB32(port: *mut c_void = "a0", table: *const u32 = "a1") = -882;
    pub fn ReleasePen(map: *mut c_void = "a0", pen: u32 = "d0") = -948;
    pub fn GetBitMapAttr(map: *mut c_void = "a0", what: u32 = "d1") -> u32 = -960;
    pub fn BestModeIDA(tags: *const Tag = "a0") -> u32 = -1050;
    pub fn WriteChunkyPixels(port: *mut c_void = "a0", left: i32 = "d0", top: i32 = "d1", right: i32 = "d2", bottom: i32 = "d3", pixels: *const u8 = "a2", row: i32 = "d4") = -1056;
}

library! { [CYBERGRAPHICS.get()]
    pub fn IsCyberModeID(mode: u32 = "d0") -> i32 = -54;
    pub fn GetCyberMapAttr(map: *mut c_void = "a0", what: u32 = "d0") -> u32 = -96;
    pub fn GetCyberIDAttr(what: u32 = "d0", mode: u32 = "d1") -> u32 = -102;
    pub fn WritePixelArray(pixels: *const c_void = "a0", from_x: u32 = "d0", from_y: u32 = "d1", row: u32 = "d2", port: *mut c_void = "a1", x: u32 = "d3", y: u32 = "d4", width: u32 = "d5", height: u32 = "d6", format: u32 = "d7") -> u32 = -126;
    pub fn LockBitMapTagList(map: *mut c_void = "a0", tags: *const Tag = "a1") -> *mut c_void = -168;
    pub fn UnLockBitMap(lock: *mut c_void = "a0") = -174;
}

library! { [KEYMAP.get()]
    pub fn MapRawKey(event: *const InputEvent = "a0", buffer: *mut u8 = "a1", length: i32 = "d1", map: *mut c_void = "a2") -> i32 = -42;
}

library! { [LOWLEVEL.get()]
    pub fn ReadJoyPort(port: u32 = "d0") -> u32 = -30;
}

const USER: u32 = 0x8000_0000;
pub const WA_IDCMP: u32 = USER + 99 + 7;
pub const WA_Flags: u32 = USER + 99 + 8;
pub const WA_Title: u32 = USER + 99 + 11;
pub const WA_CustomScreen: u32 = USER + 99 + 13;
pub const WA_InnerWidth: u32 = USER + 99 + 19;
pub const WA_InnerHeight: u32 = USER + 99 + 20;
pub const WA_PubScreen: u32 = USER + 99 + 22;
pub const WA_Width: u32 = USER + 99 + 3;
pub const WA_Height: u32 = USER + 99 + 4;

pub const SA_Width: u32 = USER + 32 + 3;
pub const SA_Height: u32 = USER + 32 + 4;
pub const SA_Depth: u32 = USER + 32 + 5;
pub const SA_Title: u32 = USER + 32 + 8;
pub const SA_Type: u32 = USER + 32 + 13;
pub const SA_DisplayID: u32 = USER + 32 + 18;
pub const SA_ShowTitle: u32 = USER + 32 + 22;
pub const SA_Quiet: u32 = USER + 32 + 24;
pub const CUSTOMSCREEN: u32 = 15;

pub const IDCMP_MOUSEBUTTONS: u32 = 1 << 3;
pub const IDCMP_MOUSEMOVE: u32 = 1 << 4;
pub const IDCMP_CLOSEWINDOW: u32 = 1 << 9;
pub const IDCMP_RAWKEY: u32 = 1 << 10;
pub const IDCMP_ACTIVEWINDOW: u32 = 1 << 18;
pub const IDCMP_INACTIVEWINDOW: u32 = 1 << 19;
pub const IDCMP_DELTAMOVE: u32 = 1 << 20;

pub const WFLG_DRAGBAR: u32 = 1 << 1;
pub const WFLG_DEPTHGADGET: u32 = 1 << 2;
pub const WFLG_CLOSEGADGET: u32 = 1 << 3;
pub const WFLG_BACKDROP: u32 = 1 << 8;
pub const WFLG_REPORTMOUSE: u32 = 1 << 9;
pub const WFLG_BORDERLESS: u32 = 1 << 11;
pub const WFLG_ACTIVATE: u32 = 1 << 12;
pub const WFLG_RMBTRAP: u32 = 1 << 16;
pub const WFLG_NOCAREREFRESH: u32 = 1 << 17;

pub const BMA_DEPTH: u32 = 4;
pub const BMA_WIDTH: u32 = 8;
pub const BMA_FLAGS: u32 = 12;
pub const BMF_STANDARD: u32 = 1 << 3;
pub const SB_SCREEN_BITMAP: u32 = 1;
pub const SB_COPY_BITMAP: u32 = 2;
pub const INVALID_ID: u32 = !0;
pub const BIDTAG_NominalWidth: u32 = USER + 4;
pub const BIDTAG_NominalHeight: u32 = USER + 5;
pub const BIDTAG_Depth: u32 = USER + 8;

pub const CYBRMATTR_DEPTH: u32 = USER + 7;
pub const CYBRMATTR_ISCYBERGFX: u32 = USER + 8;
pub const CYBRIDATTR_WIDTH: u32 = USER + 2;
pub const CYBRIDATTR_HEIGHT: u32 = USER + 3;
pub const CYBRIDATTR_DEPTH: u32 = USER + 4;
/// Four bytes for each pixel: nothing, red, green, blue.
pub const RECTFMT_ARGB: u32 = 2;
pub const LBMI_WIDTH: u32 = 0x8400_1001;
pub const LBMI_HEIGHT: u32 = 0x8400_1002;
pub const LBMI_PIXFMT: u32 = 0x8400_1004;
pub const LBMI_BYTESPERROW: u32 = 0x8400_1006;
pub const LBMI_BASEADDRESS: u32 = 0x8400_1007;

/// The beginning of `struct Window`.
#[repr(C)]
pub struct Window {
    pub next: *mut Window,
    pub left: i16,
    pub top: i16,
    pub width: i16,
    pub height: i16,
    pub mouse_y: i16,
    pub mouse_x: i16,
    pub min_width: i16,
    pub min_height: i16,
    pub max_width: u16,
    pub max_height: u16,
    pub flags: u32,
    pub menu_strip: *mut c_void,
    pub title: Str,
    pub first_request: *mut c_void,
    pub double_request: *mut c_void,
    pub request_count: i16,
    pub screen: *mut Screen,
    pub raster: *mut RastPort,
    pub border_left: i8,
    pub border_top: i8,
    pub border_right: i8,
    pub border_bottom: i8,
    pub border_raster: *mut RastPort,
    pub first_gadget: *mut c_void,
    pub parent: *mut Window,
    pub descendant: *mut Window,
    pub pointer: *mut u16,
    pub pointer_height: i8,
    pub pointer_width: i8,
    pub x_offset: i8,
    pub y_offset: i8,
    pub idcmp: u32,
    pub user_port: *mut MsgPort,
}

/// The beginning of `struct Screen`.
#[repr(C)]
pub struct Screen {
    pub next: *mut Screen,
    pub first_window: *mut Window,
    pub left: i16,
    pub top: i16,
    pub width: i16,
    pub height: i16,
    pub mouse_y: i16,
    pub mouse_x: i16,
    pub flags: u16,
    pub title: Str,
    pub default_title: Str,
    pub sizes: [i8; 9],
    pub font: *mut c_void,
    pub view_port: ViewPort,
    pub raster: RastPort,
}

#[repr(C)]
pub struct ViewPort {
    pub next: *mut ViewPort,
    pub color_map: *mut c_void,
    pub rest: [u32; 8],
}

/// The beginning of `struct RastPort`.
#[repr(C)]
pub struct RastPort {
    pub layer: *mut c_void,
    pub bitmap: *mut c_void,
}

#[repr(C)]
pub struct BitMap {
    pub bytes_per_row: u16,
    pub rows: u16,
    pub flags: u8,
    pub depth: u8,
    _pad: u16,
    pub planes: [*mut u8; 8],
}

#[repr(C)]
pub struct ScreenBuffer {
    pub bitmap: *mut BitMap,
    pub info: *mut DBufInfo,
}

/// The beginning of graphics.library's `DBufInfo`.
#[repr(C)]
pub struct DBufInfo {
    _link1: *mut c_void,
    _count1: u32,
    pub safe: Message,
    _user1: *mut c_void,
    _link2: *mut c_void,
    _count2: u32,
    pub displayed: Message,
}

#[repr(C)]
pub struct IntuiMessage {
    pub message: Message,
    pub class: u32,
    pub code: u16,
    pub qualifier: u16,
    pub address: *mut c_void,
    pub mouse_x: i16,
    pub mouse_y: i16,
    pub seconds: u32,
    pub micros: u32,
    pub window: *mut Window,
    pub link: *mut IntuiMessage,
}

#[repr(C)]
pub struct InputEvent {
    pub next: *mut InputEvent,
    pub class: u8,
    pub sub_class: u8,
    pub code: u16,
    pub qualifier: u16,
    pub address: u32,
    pub seconds: u32,
    pub micros: u32,
}
pub const IECLASS_RAWKEY: u8 = 1;

const _: () = {
    use core::mem::{offset_of, size_of};
    assert!(offset_of!(Window, raster) == 50);
    assert!(offset_of!(Window, border_left) == 54);
    assert!(offset_of!(Window, idcmp) == 82);
    assert!(offset_of!(Window, user_port) == 86);
    assert!(offset_of!(Screen, font) == 40);
    assert!(offset_of!(Screen, view_port) == 44);
    assert!(offset_of!(Screen, raster) == 84);
    assert!(offset_of!(BitMap, planes) == 8);
    assert!(offset_of!(DBufInfo, displayed) == 40);
    assert!(offset_of!(IntuiMessage, class) == 20);
    assert!(offset_of!(IntuiMessage, window) == 44);
    assert!(size_of::<InputEvent>() == 22);
};
