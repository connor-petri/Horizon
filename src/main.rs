mod deletionqueue;
mod descriptor;
mod engine;
mod frame;
mod images;
mod swapchain;
mod vulkan;

use crate::engine::Engine;


fn main() {
    let mut engine = Engine::new(1920, 1080);

    engine.run();
    engine.cleanup();
}
