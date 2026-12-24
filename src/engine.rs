use ash::vk;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

use crate::swapchain::SwapChain;
use crate::vulkan::VulkanContext;
use crate::frame::{FrameData, FRAME_OVERLAP};


pub struct Engine {
    is_initialized:     bool,
    frame_number:       u32,
    stop_rendering:     bool,

    window_extent:      vk::Extent2D,
    
    // Declaration order matters due to drop order
    frames:             Vec<FrameData>,
    swapchain:          Option<SwapChain>,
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
            swapchain: None,
            vulkan: None,
            frames: Vec::new(),
            window: None,
        }
    }

    pub fn cleanup(&mut self) {
        if !self.is_initialized {
            return;
        }

        if let Some(context) = &self.vulkan {
            unsafe { context.device.device_wait_idle().ok() };
            for frame in &mut self.frames {
                frame.destroy(&context.device);
            }
        }
        self.frames.clear();

        if let (Some(swapchain), Some(context)) = (&mut self.swapchain, &self.vulkan) {
            swapchain.destroy(&context.device);
        }
        self.swapchain = None;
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

    fn current_frame(&mut self) -> &mut FrameData {
        let index = self.frame_number as usize % FRAME_OVERLAP;
        &mut self.frames[index]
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

        

        let context = VulkanContext::new(&window);

        self.frames = (0..FRAME_OVERLAP).map(|_| FrameData::new(&context)).collect::<Vec<_>>();

        let size = window.inner_size();
        self.swapchain = Some(SwapChain::new(&context, size.width, size.height));

        self.vulkan = Some(context);
        self.window = Some(window);

        self.is_initialized = true;
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            // Hidden, minimized or covered: stop drawing. Visible again: restart the
            // chain of redraw requests.
            WindowEvent::Occluded(occluded) => {
                self.stop_rendering = occluded;
                if !occluded {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            },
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

impl Drop for Engine {
    fn drop(&mut self) {
        self.cleanup();
    }
}