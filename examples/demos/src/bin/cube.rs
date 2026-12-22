//! Textured cubes, drawn by the processor.
use demos::cube::Scene;
use demos::{options, run};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let o = options();
    let mut scene = Scene::new(o.width, o.height);
    run("Textured cubes", o, |picture, n| scene.draw(picture, n))
}
