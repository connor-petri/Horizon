use ash::vk;
use glam::Vec4;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

use crate::descriptor::{DescriptorAllocator, DescriptorLayoutBuilder, PoolSizeRatio};
use crate::swapchain::SwapChain;
use crate::vulkan::VulkanContext;
use crate::frame::{FrameData, FRAME_OVERLAP};
use crate::images::{copy_image_to_image, transition_image, AllocatedImage};
use crate::deletionqueue::DeletionQueue;


// HELPER MACROS ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~

macro_rules! load_shader {
    ($name:literal) => {
        &include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".spv"))[..]
    };
}


#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ComputePushConstants {
    data1:  Vec4,
    data2:  Vec4,
    data3:  Vec4,
    data4:  Vec4,
}

impl ComputePushConstants {
    pub fn new(data1: Vec4, data2: Vec4, data3: Vec4, data4: Vec4) -> Self {
        Self { data1, data2, data3, data4 }
    }
}

pub struct Engine {
    is_initialized:     bool,
    frame_number:       u32,
    stop_rendering:     bool,

    window_extent:      vk::Extent2D,
    
    // Declaration order matters due to drop order
    draw_image:         Option<AllocatedImage>,
    frames:             Vec<FrameData>,
    swapchain:          Option<SwapChain>,
    vulkan:             Option<VulkanContext>,
    window:             Option<Window>,

    deletion_queue:     DeletionQueue,

    global_descriptor_allocator:    Option<DescriptorAllocator>,
    draw_image_descriptor_layout:   Option<vk::DescriptorSetLayout>,
    draw_image_descriptors:         Option<vk::DescriptorSet>,

    gradient_pipeline:              Option<vk::Pipeline>,
    gradient_pipeline_layout:       Option<vk::PipelineLayout>,
}


impl Engine {
    pub fn new(width_px: u32, height_px: u32) -> Self {
        Self {
            is_initialized: false,
            frame_number: 0,
            stop_rendering: false,
            window_extent: vk::Extent2D { width: width_px, height: height_px },
            draw_image: None,
            swapchain: None,
            vulkan: None,
            frames: Vec::new(),
            window: None,
            deletion_queue: DeletionQueue::new(),
            global_descriptor_allocator: None,
            draw_image_descriptor_layout: None,
            draw_image_descriptors: None,
            gradient_pipeline: None,
            gradient_pipeline_layout: None,
        }
    }

    pub fn init_descriptors(&mut self) {
        let (Some(context), Some(draw_image)) = (&self.vulkan, &self.draw_image) else {
            return;
        };

        let device = &context.device;

        // A pool that can hold 10 sets, each with 1 storage image
        let sizes = [ PoolSizeRatio {
            descriptor_type: vk::DescriptorType::STORAGE_IMAGE,
            ratio: 1.0,
        }];

        let allocator = DescriptorAllocator::new(device, 10, &sizes);

        // Layout: binding 0 is a storage image, used by compute shaders
        let mut builder = DescriptorLayoutBuilder::new();
        builder.add_binding(0, vk::DescriptorType::STORAGE_IMAGE);
        let layout = builder.build(device, vk::ShaderStageFlags::COMPUTE);

        // One set with that layout
        let  set = allocator.allocate(device ,layout);

        // Point binding 0 of the set at the draw image
        let image_info = [vk::DescriptorImageInfo::default()
            .image_layout(vk::ImageLayout::GENERAL)
            .image_view(draw_image.image_view)];

        let draw_image_write = vk::WriteDescriptorSet::default()
            .dst_binding(0)
            .dst_set(set)
            .descriptor_type(vk::DescriptorType::STORAGE_IMAGE)
            .image_info(&image_info);

        unsafe { device.update_descriptor_sets(&[draw_image_write], &[]); }

        //Destroy the pool and the layout at shutdown
        let pool = allocator.pool;
        let device = device.clone();
        self.deletion_queue.push_fn(Box::new(move || unsafe {
            device.destroy_descriptor_pool(pool, None);
            device.destroy_descriptor_set_layout(layout, None);
        }));

        self.global_descriptor_allocator = Some(allocator);
        self.draw_image_descriptor_layout = Some(layout);
        self.draw_image_descriptors = Some(set);
    }

    pub fn init_pipelines(&mut self) {
        let (Some(context), Some(descriptor_layout)) = (&self.vulkan, self.draw_image_descriptor_layout) else {
            return;
        };

        let device = &context.device;

        // Pipeline layout: which descriptor set layouts in the popeline use
        let set_layouts = [descriptor_layout];

        let push_constant_ranges = [vk::PushConstantRange::default()
            .offset(0)
            .size(std::mem::size_of::<ComputePushConstants>() as u32)
            .stage_flags(vk::ShaderStageFlags::COMPUTE)];

        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        
        let pipeline_layout = unsafe { device.create_pipeline_layout(&layout_info, None) }
        .expect("Failed to create pipeline layout");

        // Shader module: the compiled gradient.comp (for now)
        let spv_bytes = load_shader!("gradient_color.comp");
        let spv_code = ash::util::read_spv(&mut std::io::Cursor::new(&spv_bytes[..]))
            .expect("Failed to read gradient shader");

        let module_info = vk::ShaderModuleCreateInfo::default().code(&spv_code);
        let shader_module = unsafe { device.create_shader_module(&module_info, None) }
            .expect("Failed to create shader module");

        // The pipeline: the shader + its entry point + the layout
        let stage_info = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(shader_module)
            .name(c"main");

        let pipeline_info = vk::ComputePipelineCreateInfo::default()
            .layout(pipeline_layout)
            .stage(stage_info);

        let pipeline = unsafe {
            device.create_compute_pipelines(vk::PipelineCache::null(), &[pipeline_info], None)
        }
        .expect("Failed to create compute pipeline")[0];

        // The popeline keeps its own copy of the shader, so we can delete the module
        unsafe { device.destroy_shader_module(shader_module, None) };

        let device = device.clone();
        self.deletion_queue.push_fn(Box::new(move || unsafe {
            device.destroy_pipeline_layout(pipeline_layout, None);
            device.destroy_pipeline(pipeline, None);
        }));

        self.gradient_pipeline = Some(pipeline);
        self.gradient_pipeline_layout = Some(pipeline_layout);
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

        if let (Some(draw_image), Some(context)) = (self.draw_image.take(), &mut self.vulkan) {
            draw_image.destroy(context);
        }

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

        let (Some(pipeline), Some(pipeline_layout), Some(descriptor_set)) = 
            (self.gradient_pipeline, self.gradient_pipeline_layout, self.draw_image_descriptors)
        else {
            return;
        };

        let frame_index = self.frame_number as usize % FRAME_OVERLAP;

        //  Copy this frame's handles out first, so self is free to borrow below
        let frame = self.current_frame();
        let command_buffer = frame.command_buffer;
        let fence = frame.fence;
        let swapchain_semaphore = frame.swapchain_semaphore;

        let (Some(context), Some(swapchain), Some(draw_image)) =
            (&self.vulkan, &self.swapchain, &self.draw_image)
        else {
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
        // The render semaphore belongs to the image, not to the frame slot
        let render_semaphore = swapchain.render_semaphores[image_index as usize];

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

        let draw_extent = vk::Extent2D {
            width: draw_image.image_extent.width,
            height: draw_image.image_extent.height,
        };

        // Make the draw image writable
        transition_image(device, command_buffer, draw_image.image,
            vk::ImageLayout::UNDEFINED, vk::ImageLayout::GENERAL);

        // Draw Commands dispatch
        unsafe {
            device.cmd_bind_pipeline(command_buffer, vk::PipelineBindPoint::COMPUTE, pipeline);
            device.cmd_bind_descriptor_sets(
                command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                pipeline_layout,
                0,          // First set
                &[descriptor_set],
                &[], // no dynamic effects
            );

            // Constants
            let constants = ComputePushConstants::new(
                Vec4::new(1.0, 0.0, 0.0, 1.0),  // top colour: red
                Vec4::new(0.0, 0.0, 1.0, 1.0),  // bottom colour: blue
                Vec4::ZERO,
                Vec4::ZERO,
            );
            device.cmd_push_constants(
                command_buffer,
                pipeline_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                bytemuck::bytes_of(&constants),
            );

            device.cmd_dispatch(
                command_buffer,
                draw_extent.width.div_ceil(16),
                draw_extent.height.div_ceil(16),
                1,
            );
        }

        // Get both images ready for the copy
        transition_image(device, command_buffer, draw_image.image,
            vk::ImageLayout::GENERAL, vk::ImageLayout::TRANSFER_SRC_OPTIMAL);
        transition_image(device, command_buffer, image,
            vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL);

        // Copy the draw image onto the swapchain image
        copy_image_to_image(device, command_buffer, draw_image.image, image,
            draw_extent, swapchain.extent);

        // Put the swapchain image in the layout the screen needs
        transition_image(device, command_buffer, image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::PRESENT_SRC_KHR);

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

        let mut context = VulkanContext::new(&window);

        self.frames = (0..FRAME_OVERLAP).map(|_| FrameData::new(&context)).collect::<Vec<_>>();

        let size = window.inner_size();
        self.swapchain = Some(SwapChain::new(&context, size.width, size.height));

        let draw_extent = vk::Extent3D { width: size.width, height: size.height, depth: 1 };
        self.draw_image = Some(AllocatedImage::new(
            &mut context,
            vk::Format::R16G16B16A16_SFLOAT,
            draw_extent,
            vk::ImageUsageFlags::TRANSFER_SRC
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::STORAGE
                | vk::ImageUsageFlags::COLOR_ATTACHMENT,
            vk::ImageAspectFlags::COLOR,
            "draw image",
        ));

        self.vulkan = Some(context);
        self.window = Some(window);

        self.init_descriptors();
        self.init_pipelines();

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
