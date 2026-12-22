"""vamos with what `amiga::display` needs, to test windows without opening one on this machine.

usage: python tools/vamos-display.py [--card] [--events] VAMOS_OPTIONS -- PROGRAM ARGUMENTS
vamos (amitools 0.10) has windows and screens, and can write them as PNG files:
  --display-backend png --display-output FOLDER
This script adds the few functions it lacks: WriteChunkyPixels, LoadRGB32, BestModeIDA, NextDisplayInfo
and WaitTOF of graphics.library, and with --card a cybergraphics.library, so that all screens are true colour.
--events types and clicks a little and then closes the window.
"""
import pathlib
import sys
import tempfile

from amitools.fd import read_fd
from amitools.vamos.display.base import Color, Event
from amitools.vamos.display.png import PNGDisplay, PNGFrame
from amitools.vamos.lib.GraphicsLibrary import GraphicsLibrary
from amitools.vamos.lib.KeyMapLibrary import KeyMapLibrary
from amitools.vamos.lib.LibList import vamos_libs
from amitools.vamos.lib.graphics import RastPortStruct
from amitools.vamos.libcore import create
from amitools.vamos.libcore.impl import LibImpl
from amitools.vamos.libtypes import TagList
from amitools.vamos.main import main

INVALID = 0xFFFFFFFF


def word(x):
    return (x & 0x7FFF) - (x & 0x8000)


def need(ok, text):
    """A program that breaks the rules of a function must not pass the test."""
    if not ok:
        raise RuntimeError(text)


def WriteChunkyPixels(self, ctx, rp, xstart, ystart, xstop, ystop, array, bytesperrow):
    port = RastPortStruct(ctx.mem, rp)
    state = self._raster_state(ctx, port)
    surface = self.get_rp_graphics(rp).surface
    x0, y0, x1, y1 = map(word, (xstart, ystart, xstop, ystop))
    need(0 <= x0 <= x1 and 0 <= y0 <= y1 and x1 - x0 < bytesperrow, "WriteChunkyPixels: bad rectangle")
    width = min(x1 + 1, surface.width) - x0
    for y in range(y0, min(y1 + 1, surface.height)):
        line = ctx.mem.r_block(array + (y - y0) * bytesperrow, width)
        surface.pixels[y * surface.width + x0 : y * surface.width + x0 + width] = line
        for plane, address in enumerate(state.planes):
            bits = "".join("1" if p >> plane & 1 else "0" for p in line)
            need(x0 == 0, "WriteChunkyPixels: only from the left edge on in this test")
            bits += "0" * (-len(bits) % 8)
            ctx.mem.w_block(address + y * state.stride, int(bits, 2).to_bytes(len(bits) // 8, "big"))
    surface.dirty = True


def LoadRGB32(self, ctx, vp, table):
    while count := ctx.mem.r16(table):
        first = ctx.mem.r16(table + 2)
        table += 4
        for i in range(count):
            self.SetRGB32(ctx, vp, first + i, *(ctx.mem.r32(table + 4 * c) for c in range(3)))
            self.screen_palettes[vp][first + i] = Color(*(ctx.mem.r8(table + 4 * c) for c in range(3)))
            table += 12


def BestModeIDA(self, ctx, tags):
    wish = {t.get_tag() & 0xFFFF: t.get_data() for t in TagList(ctx.mem, tags)}
    return 0x21000 if wish[4] <= 640 and wish[5] <= 512 and wish[8] <= 8 else INVALID


MODES = {0x21000: (640, 512, 8), 0x50001000: (640, 480, 24), 0x50011000: (800, 600, 24), 0x50021000: (640, 480, 16), 0x50031000: (320, 200, 24)}


def NextDisplayInfo(self, ctx, last_ID):
    known = [m for m in MODES if m == 0x21000 or "cybergraphics.library" in vamos_libs] + [INVALID]
    return known[0 if last_ID == INVALID else known.index(last_ID) + 1]


def WaitTOF(self, ctx):
    pass


graphics = []


def keep(self, old=GraphicsLibrary.__init__):
    old(self)
    graphics[:] = [self]


GraphicsLibrary.__init__ = keep

for f in (WriteChunkyPixels, LoadRGB32, BestModeIDA, NextDisplayInfo, WaitTOF):
    setattr(GraphicsLibrary, f.__name__, f)


def MapRawKey(self, ctx, event, buffer, length, keyMap):
    need(ctx.mem.r8(event + 4) == 1, "MapRawKey: not a key")
    code, qualifier = ctx.mem.r16(event + 6), ctx.mem.r16(event + 8)
    text = {0x20: "a", 0x44: "\r"}.get(code, "")
    if text and length:
        ctx.mem.w8(buffer, ord(text.upper() if qualifier & 3 else text))
    return len(text)


KeyMapLibrary.MapRawKey = MapRawKey

def present(self, scale=(1, 1), old=PNGFrame.present):
    # True colour pictures lie beside the vamos window's own pixels, which have at most 256 colours.
    self.overlay = getattr(self, "card", self.overlay)
    old(self, scale)


PNGFrame.present = present

FD = """##base _CyberGfxBase
##bias 54
##public
IsCyberModeID(displayID)(d0)
##bias 96
GetCyberMapAttr(bitMap,attribute)(a0,d0)
GetCyberIDAttr(attribute,displayID)(d0,d1)
##bias 126
WritePixelArray(src,srcX,srcY,srcMod,rp,destX,destY,sizeX,sizeY,format)(a0,d0,d1,d2,a1,d3,d4,d5,d6,d7)
##bias 168
LockBitMapTagList(bitMap,tags)(a0,a1)
UnLockBitMap(handle)(a0)
##end
"""


class CyberGraphicsLibrary(LibImpl):
    """A card with some true colour modes; whatever is chosen has 640 x 480 pixels here."""

    lock = 0

    def get_version(self):
        return 41

    def IsCyberModeID(self, ctx, displayID):
        return displayID in MODES and displayID != 0x21000

    def GetCyberMapAttr(self, ctx, bitMap, attribute):
        return {0x80000007: 32, 0x80000008: 1}[attribute]

    def GetCyberIDAttr(self, ctx, attribute, displayID):
        need(self.IsCyberModeID(ctx, displayID), "GetCyberIDAttr: unknown mode")
        return MODES[displayID][attribute - 0x80000002]

    def WritePixelArray(self, ctx, src, srcX, srcY, srcMod, rp, destX, destY, sizeX, sizeY, format):
        need(format == 2, "WritePixelArray: only RECTFMT_ARGB in this test")
        window = graphics[0].get_rp_graphics(rp)
        frame, window.present_pending = window.frame, True
        srcX, srcY, srcMod, destX, destY, sizeX, sizeY = (n & 0xFFFF for n in (srcX, srcY, srcMod, destX, destY, sizeX, sizeY))
        rgba = bytearray(getattr(frame, "card", frame.rgba))
        width = min(sizeX, frame.width - destX)
        for y in range(min(sizeY, frame.height - destY)):
            line = bytearray(ctx.mem.r_block(src + (srcY + y) * srcMod + srcX * 4, width * 4))
            need(not any(line[0::4]), "WritePixelArray: alpha must be 0")
            out = bytearray(width * 4)
            out[0::4], out[1::4], out[2::4], out[3::4] = line[1::4], line[2::4], line[3::4], b"\xff" * width
            start = ((destY + y) * frame.width + destX) * 4
            rgba[start : start + width * 4] = out
        frame.card = bytes(rgba)
        return sizeX * sizeY

    def LockBitMapTagList(self, ctx, bitMap, tags):
        self.lock = ctx.alloc.alloc_mem(640 * 480 * 4)
        values = {0x84001001: 640, 0x84001002: 480, 0x84001004: 11, 0x84001006: 2560, 0x84001007: self.lock}
        for t in TagList(ctx.mem, tags):
            ctx.mem.w32(t.get_data(), values[t.get_tag()])
        return 0x1234

    def UnLockBitMap(self, ctx, handle):
        need(handle == 0x1234 and self.lock, "UnLockBitMap: nothing is locked")
        window = next(iter(graphics[0].rp_graphics_map.values()))
        frame, window.present_pending = window.frame, True
        rgba = bytearray(b"\xff" * len(frame.rgba))
        for y in range(frame.height):
            line = ctx.mem.r_block(self.lock + y * 2560, frame.width * 4)
            start = y * frame.width * 4
            for c in range(3):
                rgba[start + c : start + frame.width * 4 : 4] = line[c + 1 :: 4]
        frame.card = bytes(rgba)
        ctx.alloc.free_mem(self.lock, 640 * 480 * 4)
        self.lock = 0


def add_library(name, cls, fd_text):
    with tempfile.TemporaryDirectory() as folder:
        path = pathlib.Path(folder) / "lib.fd"
        path.write_text(fd_text)
        fd = read_fd(str(path))
    fd.add_std_calls()
    vamos_libs[name] = cls
    old = create.read_lib_fd
    create.read_lib_fd = lambda lib, *a: fd if lib == name else old(lib, *a)


def add_events():
    old, count = PNGDisplay.poll, [0]
    script = [
        ("key", dict(raw_key=(False, 0x20, 0))),
        ("key", dict(raw_key=(False, 0xA0, 0))),
        ("key", dict(raw_key=(False, 0x20, 1))),
        ("motion", dict(x=30, y=40)),
        ("button_down", dict(x=31, y=41, button=1)),
        ("button_up", dict(x=32, y=42, button=1)),
        ("key", dict(raw_key=(False, 0x7A, 0))),
        ("key", dict(raw_key=(False, 0x4C, 0x200))),
        ("close", {}),
    ]

    def poll(self, wait_ms=0, limit=64):
        if not self.windows or not script:
            return old(self, wait_ms, limit)
        count[0] += 1
        kind, more = script.pop(0)
        return [Event(kind, next(iter(self.windows)), **more)]

    PNGDisplay.poll = poll


args = sys.argv[1:]
while args and args[0] in ("--card", "--events"):
    if args.pop(0) == "--card":
        add_library("cybergraphics.library", CyberGraphicsLibrary, FD)
    else:
        add_events()
sys.exit(main(args=args))
