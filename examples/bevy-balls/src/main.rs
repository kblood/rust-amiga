//! Bevy on AmigaOS: balls that bounce, as entities with components, systems, states, messages and
//! observers. Bevy's renderer is not used; a system draws into a picture, which `amiga::display` shows.
//!
//! `bevy-balls frames=N` computes N steps, shows nothing and prints a checksum, the same everywhere.
#[cfg(not(target_os = "amigaos"))]
use same_maths as _;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use std::time::{Duration, Instant};

const WIDTH: usize = 320;
const HEIGHT: usize = 200;

#[derive(Component)]
struct Speed(Vec3);
#[derive(Component)]
struct Ball {
    radius: f32,
    color: u32,
}
#[derive(Component)]
struct Shadow;

#[derive(Message)]
struct Bounced(Entity);
#[derive(Event)]
struct Hit {
    ball: Entity,
}
#[derive(Resource, Default)]
struct Bounces(u32);
#[derive(Resource)]
struct Picture(Vec<u32>);

#[derive(States, Default, Debug, Clone, PartialEq, Eq, Hash)]
enum Stage {
    #[default]
    Loading,
    Playing,
}

fn load(mut commands: Commands, mut next: ResMut<NextState<Stage>>) {
    for i in 0..12u32 {
        let hue = i as f32 * 30.0;
        let c = Color::hsl(hue, 0.9, 0.55).to_srgba().to_u8_array();
        let ball = commands
            .spawn((
                Ball { radius: 8.0 + (i % 5) as f32 * 3.0, color: u32::from_be_bytes([0, c[0], c[1], c[2]]) },
                Transform::from_xyz(30.0 + 22.0 * i as f32, 100.0 + 5.0 * i as f32, 0.0),
                Speed(Vec3::new(40.0 + 9.0 * i as f32, 0.0, 0.0)),
            ))
            .id();
        commands.spawn((Shadow, Transform::from_xyz(4.0, -4.0, 0.0), ChildOf(ball)));
    }
    next.set(Stage::Playing);
}

fn fall(time: Res<Time>, mut balls: Query<(Entity, &Ball, &mut Transform, &mut Speed)>, mut bounced: MessageWriter<Bounced>) {
    let dt = time.delta_secs();
    for (id, ball, mut at, mut speed) in &mut balls {
        speed.0.y -= 180.0 * dt;
        at.translation += speed.0 * dt;
        let (r, p) = (ball.radius, &mut at.translation);
        if p.y < r {
            p.y = r;
            speed.0.y = speed.0.y.abs();
            bounced.write(Bounced(id));
        }
        if p.x < r || p.x > WIDTH as f32 - r {
            p.x = p.x.clamp(r, WIDTH as f32 - r);
            speed.0.x = -speed.0.x;
            bounced.write(Bounced(id));
        }
    }
}

fn tell(mut bounced: MessageReader<Bounced>, mut commands: Commands) {
    for b in bounced.read() {
        commands.trigger(Hit { ball: b.0 });
    }
}

/// An observer: a ball that hits something becomes a little darker and in the end bright again.
fn hit(hit: On<Hit>, mut balls: Query<&mut Ball>, mut bounces: ResMut<Bounces>) {
    bounces.0 += 1;
    if let Ok(mut b) = balls.get_mut(hit.ball) {
        let c = b.color;
        b.color = if c & 0x00C0_C0C0 == 0 { (c << 2) & 0x00FF_FFFF | 0x0030_3030 } else { c - (c >> 3 & 0x001F_1F1F) };
    }
}

fn disc(picture: &mut [u32], centre: Vec3, radius: f32, color: impl Fn(u32) -> u32) {
    let (cx, cy) = (centre.x, HEIGHT as f32 - centre.y);
    let line = |v: f32, end: usize| v.max(0.0).min(end as f32) as usize;
    for y in line(cy - radius, HEIGHT)..line(cy + radius + 1.0, HEIGHT) {
        let dy = y as f32 + 0.5 - cy;
        for x in line(cx - radius, WIDTH)..line(cx + radius + 1.0, WIDTH) {
            let dx = x as f32 + 0.5 - cx;
            if dx * dx + dy * dy < radius * radius {
                let p = &mut picture[y * WIDTH + x];
                *p = color(*p);
            }
        }
    }
}

fn draw(mut picture: ResMut<Picture>, balls: Query<(&Ball, &GlobalTransform, &Children)>, shadows: Query<&GlobalTransform, With<Shadow>>) {
    let picture = &mut picture.0;
    for (y, line) in picture.chunks_exact_mut(WIDTH).enumerate() {
        line.fill(0x0020_3050 + (y as u32 / 4) * 0x0001_0101);
    }
    for (ball, _, children) in &balls {
        for s in shadows.iter_many(children).flatten() {
            disc(picture, s.translation(), ball.radius, |p| p >> 1 & 0x007F_7F7F);
        }
    }
    for (ball, at, _) in &balls {
        disc(picture, at.translation(), ball.radius, |_| ball.color);
    }
}

#[cfg(target_os = "amigaos")]
mod show {
    use super::*;
    use amiga::display::{Display, Event, key};
    use bevy::input::keyboard::KeyCode;

    /// Bevy's keyboard, filled from the window's events.
    pub fn run(app: &mut App) -> Result<u32, Box<dyn std::error::Error>> {
        let mut display = Display::window("Bevy on AmigaOS", WIDTH, HEIGHT)?;
        let mut n = 0;
        loop {
            while let Some(e) = display.event() {
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                match e {
                    Event::Close | Event::Key { code: key::ESCAPE, .. } => return Ok(n),
                    Event::Key { code: key::SPACE, down: true, .. } => keys.press(KeyCode::Space),
                    Event::Key { code: key::SPACE, .. } => keys.release(KeyCode::Space),
                    _ => {}
                }
            }
            app.update();
            display.show(&app.world().resource::<Picture>().0);
            n += 1;
        }
    }
}

/// The space bar throws all balls up.
fn throw(keys: Res<ButtonInput<KeyCode>>, mut balls: Query<&mut Speed>) {
    if keys.just_pressed(KeyCode::Space) {
        for mut s in &mut balls {
            s.0.y += 120.0;
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let start = Instant::now();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, TransformPlugin, bevy::input::InputPlugin))
        .insert_resource(Picture(vec![0; WIDTH * HEIGHT]))
        .init_resource::<Bounces>()
        .init_state::<Stage>()
        .add_message::<Bounced>()
        .add_observer(hit)
        .add_systems(OnEnter(Stage::Loading), load)
        .add_systems(Update, (throw, fall, tell).chain().run_if(in_state(Stage::Playing)))
        .add_systems(PostUpdate, draw.after(TransformSystems::Propagate));
    let frames = std::env::args().skip(1).find_map(|a| a.strip_prefix("frames=")?.parse::<u32>().ok());
    // Without a window every step is 1/25 s, so that the result does not depend on the machine.
    if cfg!(not(target_os = "amigaos")) || frames.is_some() {
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(40)));
        let n = frames.unwrap_or(100);
        app.update();
        let first = start.elapsed();
        for _ in 1..n {
            app.update();
        }
        let rest = (start.elapsed() - first).as_secs_f32() * 1000.0 / n.saturating_sub(1).max(1) as f32;
        let sum = app.world().resource::<Picture>().0.iter().fold(0x811C_9DC5u32, |s, p| (s ^ p).wrapping_mul(0x0100_0193));
        let bounces = app.world().resource::<Bounces>().0;
        println!("start and first step {} ms, then {rest:.1} ms each; {bounces} bounces, checksum {sum:08x}", first.as_millis());
        return Ok(());
    }
    #[cfg(target_os = "amigaos")]
    println!("{} pictures", show::run(&mut app)?);
    Ok(())
}
