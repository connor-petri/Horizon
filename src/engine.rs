use ash::vk;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};


pub struct Engine {
    is_initialized:     bool,
    frame_number:       u32,
    stop_rendering:     bool,

    window_extent:      vk::Extent2D,
    window:             Option<Window>,
}


impl Engine {
    pub fn new(width_px: u32, height_px: u32) -> Self {
        Self {
            is_initialized: false,
            frame_number: 0,
            stop_rendering: false,
            window_extent: vk::Extent2D { width: width_px, height: height_px },
            window: None,
        }
    }

    pub fn cleanup(&mut self) {
        if !self.is_initialized {
            return;
        }

        self.window = None;
        self.is_initialized = false;
    }

    pub fn draw() {
        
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

        self.window = Some(window);
        self.is_initialized = true;
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            },
            _ => {},
        }
    }
}