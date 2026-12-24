use ash::vk;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

use crate::vulkan::VulkanContext;


pub struct Engine {
    is_initialized:     bool,
    frame_number:       u32,
    stop_rendering:     bool,

    window_extent:      vk::Extent2D,
    // Declared before window so it is always dropped first.
    vulkan:             Option<VulkanContext>,
    window:             Option<Window>,
}


impl Engine {
    pub fn new(width_px: u32, height_px: u32) -> Self {
        Self {
            is_initialized: false,
            frame_number: 0,
            stop_rendering: false,
            window_extent: vk::Extent2D { width: width_px, height: height_px },
            vulkan: None,
            window: None,
        }
    }

    pub fn cleanup(&mut self) {
        if !self.is_initialized {
            return;
        }

        // The surface must be destroyed before the window it belongs to.
        self.vulkan = None;
        self.window = None;
        self.is_initialized = false;
        self.frame_number = 0;
    }

    pub fn draw(&mut self) {
        
    }

    pub fn run(&mut self) {
        let event_loop = EventLoop::new().expect("Failed to create event loop");
        event_loop.run_app(self).expect("Event loop error");
    }
}


impl ApplicationHandler for Engine {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return
        }

        let attributes = Window::default_attributes()
                            .with_title("Horizon Engine")
                            .with_inner_size(
                                PhysicalSize::new(
                                    self.window_extent.width,
                                    self.window_extent.height
                                ));

        let window = event_loop
                                .create_window(attributes)
                                .expect("Failed to open window");

        self.vulkan = Some(VulkanContext::new(&window));
        self.window = Some(window);
        self.is_initialized = true;
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                if self.stop_rendering {
                    return;
                }

                self.draw();

                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            },
            _ => {},
        }
    }
}