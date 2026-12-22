//! Prints what comes from keyboard and mouse until the window is closed.
#[cfg(target_os = "amigaos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use amiga::display::{Display, Event, joypad};
    let mut d = Display::window("Press keys", 320, 100)?;
    let picture: Vec<u32> = (0..320 * 100).map(|i| (i % 320 * 255 / 319 * 0x0001_0100 + i / 320) as u32).collect();
    d.show(&picture);
    println!("window with {} bits, joypad {:x}", d.depth(), joypad(1));
    loop {
        let e = d.wait_event();
        println!("{e:?}");
        if e == Event::Close {
            return Ok(());
        }
    }
}
#[cfg(not(target_os = "amigaos"))]
fn main() {
    println!("only for AmigaOS");
}
