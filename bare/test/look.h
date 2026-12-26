// Starts a disk on an emulated Amiga without a window, moves the mouse, presses keys and keeps pictures: what every game can use. A
// game makes a program of its own of it: a class on top of `Look` that knows its orders, and a `main` that calls `look`; look.cpp
// is one without orders of its own. It is linked with the emulator vAmiga (MPL-2.0) only for tests and is never shipped.
//
//   look <a500|aga> <rom> <extended rom> <fast memory in KB> <disk or - for none> <orders> <folder for the pictures> [hard disk image]
//   With a hard disk image the A1200 gets its IDE controller and the image as hard drive 0.
//
// Orders, one on a line, times in pictures (50 a second):
//   run 200                 let the machine run
//   move 40 -10             the mouse, in counts (one count is one place on the screen)
//   left, right             press and let go a button
//   key 40                  press and let go a key, its Amiga code in hexadecimal
//   picture quay 20         keep the screen as quay.ppm; fewer than 20 colours is a fault
//   disk after.adf          keep the disk as it is now
//   hdf after.hdf           keep the hard disk image as it is now (with a hard disk image only)
//   out                     take the disk out
//   in after.adf protected  put in a disk that was kept, protected or not
//   in1 b.adf, out1         the same with the second drive
//   disks a-1.adf a-2.adf   the disks of the game, the first of them is in the drive: from now on the player puts in the one that the
//                           game asks for (`Look::wanted`), as somebody at the machine would. `disk` then keeps the first one, `out`
//                           leaves the drive empty until an `in`, which is the first one again, and `reset` starts from the first one
//   reset                   switch off and on again, the disk stays in
//   tasks                   what each task of the system waits for, and whose the blitter is
//   watch walk.txt          note where the processor is while it works; `watch` alone ends it and writes them down. The first line
//                           of the file is the place of the told words, so that the addresses can be found in the linker's map
//   told 8 3 200            until word 8 of the told words is 3, for 200 pictures at most
//   word 8 3                word 8 must be 3 now
//
// The told words: a program that wants to be tested keeps a table of words, the first eight of which are the marks of `mark` below,
// written last. Behind them it says what the test wants to know.
#pragma once
#include "vaconfig.h"
#include "VAmiga.h"
#include "Emulator.h"
#include "Amiga.h"
#include <algorithm>
#include <chrono>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <functional>
#include <iostream>
#include <map>
#include <set>
#include <sstream>
#include <vector>

using namespace vamiga;

// Where the processor was, while `watch` is on, and how often.
static std::map<u32, int> places;
static bool watching = false;

static void run(VAmiga &v, int frames) {
    // Whole pictures, one after the other: the same orders always give the same pictures.
    v.call([&] {
        Amiga &amiga = v.getAmiga();
        for (int i = 0; i < frames; i++) {
            const auto frame = amiga.agnus.pos.frame;
            // Every fourth row of the beam.
            for (Cycle next = amiga.agnus.clock; watching && amiga.agnus.pos.frame == frame;) {
                amiga.cpu.execute();
                if (amiga.agnus.clock >= next) places[amiga.cpu.getPC0()]++, next += 4 * 227 * 8;
            }
            amiga.computeFrame();
        }
    });
}

static int picture(VAmiga &v, const std::filesystem::path &file) {
    // The part of the picture a screen shows, every row twice.
    const int left = 4 * 0x31 - 4 * int(HBLANK_MIN), top = 26, wide = 716, high = 285;
    std::set<u32> colours;
    std::ofstream out(file, std::ios::binary);
    out << "P6 " << wide << " " << 2 * high << " 255\n";
    v.call([&] {
        const Texel *dots = v.getAmiga().denise.pixelEngine.stablePtr();
        for (int y = 0; y < 2 * high; y++) {
            for (int x = 0; x < wide; x++) {
                u32 c = u32(dots[(top + y / 2) * HPIXELS + left + x]);
                colours.insert(c & 0xFFFFFF);
                out.put(char(c)).put(char(c >> 8)).put(char(c >> 16));
            }
        }
    });
    return int(colours.size());
}

struct Look {
    VAmiga &v;
    std::filesystem::path folder;
    // Pictures since the start, and what went wrong.
    int at = 0, faults = 0;
    // The place of the told words; 0: not found yet.
    u32 words = 0;
    // The disks of the game (`disks`), which of them is in the drive (0: none, and the player leaves it so), and how often one was changed.
    std::vector<std::filesystem::path> disks;
    int inside = 1, swaps = 0;

    Look(VAmiga &v) : v(v) {}
    virtual ~Look() {}

    // What a game may know better: an order of its own (false: it is none of them), the disk that it asks for (from 1, 0: none), whether the told
    // words are those of the running game, what is good to know after a fault, and that the machine will be switched off.
    virtual bool order(const std::string &, std::istream &, const std::string &) { return false; }
    virtual int wanted() { return 0; }
    virtual bool there() { return find(); }
    virtual void fault() {}
    virtual void off() {}

    int word(int i) { return v.mem.debugger.spypeek16(Accessor::CPU, words + 2 * i); }
    int place(int i) { return i16(word(i)); }
    long number(int i) { return long(word(i)) << 16 | word(i + 1); }
    static u16 mark(int i) { return u16(i * 0x1b35) ^ 0x4a7d; }

    bool find() {
        auto here = [&](u32 a) {
            for (int i = 0; i < 8; i++) if (v.mem.debugger.spypeek16(Accessor::CPU, a + 2 * i) != mark(i)) return false;
            return true;
        };
        if (words && here(words)) return true;
        words = 0;
        for (auto [from, to] : {std::pair<u32, u32>{0xC00000, 0xC80000}, {0, 0x200000}, {0x200000, 0x400000}})
            for (u32 a = from; a < to; a += 2)
                if (here(a)) { words = a; return true; }
        return false;
    }

    void plain(int frames) { run(v, frames); at += frames; }
    void go(int frames) {
        // Whoever sits there sees within a second that a disk is asked for.
        for (; frames > 0; frames -= 50) {
            plain(std::min(frames, 50));
            if (disks.empty() || !inside || !there()) continue;
            int nr = wanted();
            if (nr && nr <= int(disks.size())) put(nr);
        }
    }
    // The disk that is in goes back to its file, with what was saved on it.
    void put(int nr) {
        if (inside == nr) return;
        if (inside) v.df0.writeToFile(disks[inside - 1]);
        v.df0.ejectDisk();
        plain(150);
        v.df0.insert(disks[nr - 1], false);
        inside = nr;
        swaps++;
    }
    void wait(const std::string &what, int most, const std::function<bool()> &done) {
        for (int i = 0; !(there() && done()); i++) {
            if (i > most) throw std::runtime_error("waited too long: " + what);
            go(1);
        }
    }
    void button(bool left, int pictures) {
        auto &mouse = v.controlPort1.mouse;
        mouse.trigger(left ? GamePadAction::PRESS_LEFT : GamePadAction::PRESS_RIGHT);
        go(pictures);
        mouse.trigger(left ? GamePadAction::RELEASE_LEFT : GamePadAction::RELEASE_RIGHT);
        go(pictures);
    }
    void key(int code, int pictures) {
        v.keyboard.press(KeyCode(code));
        go(pictures);
        v.keyboard.release(KeyCode(code));
        go(pictures);
    }
    // The counters have eight bits: no more than a hand would do in one picture.
    void move(int x, int y) {
        while (x || y) {
            int dx = std::clamp(x, -30, 30), dy = std::clamp(y, -30, 30);
            v.controlPort1.mouse.setDxDy(dx, dy);
            go(1);
            x -= dx;
            y -= dy;
        }
        go(2);
    }
    // The lists of Exec, for when something stands still. What has no name is not looked at.
    void tasks() {
        auto half = [&](u32 a) { return v.mem.debugger.spypeek16(Accessor::CPU, a); };
        auto full = [&](u32 a) { return u32(half(a)) << 16 | half(a + 2); };
        auto name = [&](u32 node) {
            std::string s;
            for (u32 a = full(node + 10); a && s.size() < 40; a++) {
                char c = char(half(a & ~1) >> (a & 1 ? 0 : 8));
                if (!c) break;
                s += c < ' ' || c > '~' ? '?' : c;
            }
            return s;
        };
        auto each = [&](u32 list, auto f) {
            u32 node = full(list);
            for (int i = 0; i < 60 && node && full(node); i++, node = full(node)) f(node);
        };
        const u32 exec = full(4);
        auto show = [&](u32 t) {
            std::cout << "  task $" << t << " `" << name(t) << "`: priority and state " << half(t + 8) << " " << half(t + 14) << ", waits for $"
                      << full(t + 22) << ", has $" << full(t + 26) << std::endl;
        };
        std::cout << std::hex << "  dma $" << half(0xdff002) << ", interrupts $" << half(0xdff01c) << " $" << half(0xdff01e) << std::endl;
        show(full(exec + 276));
        each(exec + 406, show);
        each(exec + 420, show);
        // The drive's task once more by the word of its device: it may be lost, ready (state 3) and in no list.
        each(exec + 350, [&](u32 d) {
            if (name(d) != "trackdisk.device") return;
            for (u32 a = d + 34; a < d + 400; a += 2)
                if (u32 t = full(a); t > 0x400 && t < 0x200000 && !(t & 1) && half(t + 8) >> 8 == 1 && name(t) == "trackdisk.device") {
                    show(t);
                    break;
                }
        });
        each(exec + 378, [&](u32 l) {
            if (name(l) == "graphics.library") std::cout << "  the blitter belongs to $" << full(l + 188) << ", first who waits $" << full(l + 174) << std::endl;
        });
        std::cout << std::dec;
    }

    // One line of the orders.
    void line(const std::string &line) {
        std::istringstream words(line);
        std::string what;
        if (!(words >> what) || what[0] == '#') return;
        if (order(what, words, line)) {
        } else if (what == "run") {
            int frames = 0;
            words >> frames;
            go(frames);
        } else if (what == "move") {
            int x = 0, y = 0;
            words >> x >> y;
            move(x, y);
        } else if (what == "left" || what == "right") {
            button(what == "left", 4);
        } else if (what == "key") {
            int code = 0;
            words >> std::hex >> code;
            key(code, 4);
        } else if (what == "picture") {
            std::string name;
            int least = 0;
            words >> name >> least;
            int colours = picture(v, folder / (name + ".ppm"));
            std::cout << at / 50.0 << " s: " << name << ", " << colours << " colours, processor at $" << std::hex
                      << v.cpu.getInfo().pc0 << std::dec << std::endl;
            if (colours < least) {
                std::cout << "  too few, at least " << least << " were asked for; D0 to D7, A0 to A7:" << std::hex;
                auto cpu = v.cpu.getInfo();
                for (u32 d : cpu.d) std::cout << " " << d;
                for (u32 r : cpu.a) std::cout << " " << r;
                std::cout << std::dec << std::endl;
                faults++;
            }
        } else if (what == "disk") {
            std::string name;
            words >> name;
            if (inside > 1) std::filesystem::copy_file(disks[0], folder / name, std::filesystem::copy_options::overwrite_existing);
            else v.df0.writeToFile(folder / name);
        } else if (what == "disks") {
            for (std::string name; words >> name;) disks.push_back(folder / name);
        } else if (what == "hdf") {
            // With a hard disk image: keep the image as it is now (the saved games are on it).
            std::string name;
            words >> name;
            v.hd0.writeToFile(folder / name);
        } else if (what == "out") {
            v.df0.ejectDisk();
            inside = 0;
        } else if (what == "in") {
            std::string name, more;
            words >> name >> more;
            v.df0.insert(folder / name, more == "protected");
            if (!disks.empty()) disks[0] = folder / name;
            inside = 1;
        } else if (what == "out1") {
            v.df1.ejectDisk();
        } else if (what == "in1") {
            // Drive 1: the disk that the game can read there without a prompt.
            std::string name, more;
            words >> name >> more;
            v.df1.insert(folder / name, more == "protected");
        } else if (what == "reset") {
            off();
            if (!disks.empty()) put(1);
            v.hardReset();
        } else if (what == "tasks") {
            tasks();
        } else if (what == "watch") {
            static std::string name;
            watching = bool(words >> name);
            if (!watching) {
                std::ofstream out(folder / name);
                out << std::hex << this->words << std::dec << "\n";
                for (auto [place, times] : places) out << std::hex << place << " " << std::dec << times << "\n";
            }
            places.clear();
        } else if (what == "told" || what == "word") {
            int i = 0, n = 0, most = 0;
            words >> i >> n >> most;
            if (what == "told") wait(line, most, [&] { return word(i) == n; });
            else if (!there()) throw std::runtime_error("there are no told words");
            else if (int got = word(i); got != n) throw std::runtime_error("it is " + std::to_string(got));
        } else throw std::runtime_error("unknown order");
    }
};

template <class Game> int look(int n, char **a) {
    if (n != 8 && n != 9) {
        std::cerr << "look <a500|aga> <rom> <extended rom> <fast KB> <disk or -> <orders> <folder> [hard disk image]" << std::endl;
        return 2;
    }
    try {
        VAmiga v;
        v.launch();
        const bool aga = std::string(a[1]) == "aga";
        v.set(Opt::AMIGA_VIDEO_FORMAT, i64(TV::PAL));
        v.set(Opt::CPU_REVISION, i64(aga ? CPURev::M68EC020 : CPURev::M68000));
        v.set(Opt::CPU_OVERCLOCKING, aga ? 2 : 0);
        v.set(Opt::AGNUS_REVISION, i64(aga ? AgnusRevision::AGA : AgnusRevision::OCS));
        v.set(Opt::DENISE_REVISION, i64(aga ? DeniseRev::AGA : DeniseRev::OCS));
        v.set(Opt::MOBO_MODEL, i64(aga ? MotherboardModel::A1200 : MotherboardModel::A500));
        v.set(Opt::MEM_CHIP_RAM, aga ? 2048 : 512);
        v.set(Opt::MEM_SLOW_RAM, aga ? 0 : 512);
        v.set(Opt::MEM_FAST_RAM, std::atoi(a[4]));
        const bool hdf = a[8] != nullptr;
        v.set(Opt::HDC_CONNECT, hdf, 0);
        v.set(Opt::MON_PALETTE, i64(Palette::RGB)); // the colours as they are, not as an old screen shows them
        v.set(Opt::DENISE_FRAME_SKIPPING, 0); // else a picture may be 16 old
        v.mem.loadRom(std::filesystem::path(a[2]));
        v.mem.loadExt(std::filesystem::path(a[3]));
        v.warpOn(1);
        v.set(Opt::DRIVE_CONNECT, true, 1); // DF1, for the orders `in1` and `out1`
        if (std::string(a[5]) != "-") v.df0.insert(std::filesystem::path(a[5]), false);
        if (hdf) v.hd0.attach(std::filesystem::path(a[8]));
        v.powerOn();

        Game game(v);
        game.folder = a[7];
        std::filesystem::create_directories(game.folder);
        std::ifstream orders(a[6]);
        if (!orders) throw std::runtime_error("no such file with orders");
        auto start = std::chrono::steady_clock::now();
        for (std::string line; std::getline(orders, line);) try {
            game.line(line);
        } catch (std::exception &e) {
            // The rest would only go wrong too.
            std::cout << game.at / 50.0 << " s, `" << line << "`: " << e.what() << std::endl;
            if (game.there()) game.fault();
            picture(v, game.folder / "fault.ppm");
            game.faults++;
            break;
        }
        std::chrono::duration<double> took = std::chrono::steady_clock::now() - start;
        std::cout << game.at / 50.0 << " s of the Amiga in " << took.count() << " s, " << game.swaps << " changes of the disk" << std::endl;
        v.powerOff();
        return game.faults ? 1 : 0;
    } catch (std::exception &e) {
        std::cerr << "fault: " << e.what() << std::endl;
        return 2;
    }
}
