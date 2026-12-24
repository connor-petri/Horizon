use ash::vk;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

use crate::swapchain::SwapChain;
use crate::vulkan::VulkanContext;
use crate::frame::{FrameData, FRAME_OVERLAP};
use crate::images;
use crate::deletionqueue::DeletionQueue;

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

    deletion_queue:     DeletionQueue,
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
            deletion_queue: DeletionQueue::new(),
        }
    }

    pub fn cleanup(&mut self) {
        if !self.is_initialized {
            return;
        }

        if let Some(context) = &self.vulkan {
            unsafe { context.device.device_wait_idle().ok() };
            for frame in &mut self.frames {
                frame.deletion_queue.flush();
                frame.destroy(&context.device);
            }
        }
        self.frames.clear();

        self.deletion_queue.flush();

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

    pub fn run(&mut self) {
        let event_loop = EventLoop::new().expect("Failed to create event loop");
        event_loop.run_app(self).expect("Event loop error");
    }

    pub fn current_frame(&mut self) -> &mut FrameData {
        let index = self.frame_number as usize % FRAME_OVERLAP;
        &mut self.frames[index]
    }

    pub fn draw(&mut self) {
        const TIMEOUT_NS: u64 = 1_000_000_000; // 1 second in nanoseconds

        if !self.is_initialized {
            return;
        }

        let frame_index = self.frame_number as usize % FRAME_OVERLAP;

        //  Copy this frame's handles out first, so self is free to borrow below
        let frame = self.current_frame();
        let command_buffer = frame.command_buffer;
        let fence = frame.fence;
        let swapchain_semaphore = frame.swapchain_semaphore;
        let render_semaphore = frame.render_semaphore;

        let (Some(context), Some(swapchain)) = (&self.vulkan, &self.swapchain) else {
            return;
        };

        let device = &context.device;

        // Wait until the GPU has finished the last frame that used this slot
        unsafe {
            device.wait_for_fences(&[fence], true, TIMEOUT_NS)
                .expect("Failed to wait for fence");
        }

        self.frames[frame_index].deletion_queue.flush();

        unsafe {
            device.reset_fences(&[fence]).expect("Failed to reset fence");
        }

        // Ask the swapchain for an image to render to. The block's value is
        // assigned outside it, so image_index stays in scope afterwards.
        let (image_index, _suboptimal) = unsafe {
            swapchain.loader.acquire_next_image(
                swapchain.swapchain,
                TIMEOUT_NS,
                swapchain_semaphore,
                vk::Fence::null(),
            )
        }
        .expect("Failed to acquire next image");

        let image = swapchain.images[image_index as usize];

        // Start recording this frame's command buffer
        let begin_info = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        unsafe {
            device
                .reset_command_buffer(command_buffer, vk::CommandBufferResetFlags::empty())
                .expect("Failed to reset command buffer");

            device.begin_command_buffer(command_buffer, &begin_info)
                .expect("Failed to begin command buffer");
        }

        // Make the image writable
        images::transition_image(device, command_buffer, image, vk::ImageLayout::UNDEFINED, vk::ImageLayout::GENERAL);

        // TESTING ONLY: Clear to a blue that pulses with the frame number
        let flash = (self.frame_number as f32 / 120.0).sin().abs();
        let clear_value = vk::ClearColorValue {
            float32: [0.0, 0.0, flash, 1.0],
        };
        let clear_range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .level_count(vk::REMAINING_MIP_LEVELS)
            .layer_count(vk::REMAINING_ARRAY_LAYERS);

        unsafe {
            device.cmd_clear_color_image(
                command_buffer,
                image,
                vk::ImageLayout::GENERAL,
                &clear_value,
                &[clear_range],
            );
        }

        // Put the image in the layout the screen needs
        images::transition_image(device, command_buffer, image, vk::ImageLayout::GENERAL, vk::ImageLayout::PRESENT_SRC_KHR);

        unsafe {
            device.end_command_buffer(command_buffer)
                .expect("Failed to end command buffer");
        }

        // Submit: wait for the swapchain image, signal when rendering is done
        let command_infos = [vk::CommandBufferSubmitInfo::default().command_buffer(command_buffer)];
        let wait_infos = [vk::SemaphoreSubmitInfo::default()
            .semaphore(swapchain_semaphore)
            .stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
            .value(1)];
        let signal_infos = [vk::SemaphoreSubmitInfo::default()
            .semaphore(render_semaphore)
            .stage_mask(vk::PipelineStageFlags2::ALL_GRAPHICS)
            .value(1)];
        let submit_info = vk::SubmitInfo2::default()
            .command_buffer_infos(&command_infos)
            .wait_semaphore_infos(&wait_infos)
            .signal_semaphore_infos(&signal_infos);

        unsafe {
            device.queue_submit2(context.graphics_queue, &[submit_info], fence)
                .expect("Failed to submit command buffer");
        }

        // Present: show the image once rendering has finished
        let swapchains = [swapchain.swapchain];
        let wait_semaphores = [render_semaphore];
        let image_indices = [image_index];
        let present_info = vk::PresentInfoKHR::default()
            .swapchains(&swapchains)
            .wait_semaphores(&wait_semaphores)
            .image_indices(&image_indices);

        unsafe {
            swapchain.loader.queue_present(context.graphics_queue, &present_info)
                .expect("Failed to present swapchain image");
        }

        self.frame_number += 1;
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