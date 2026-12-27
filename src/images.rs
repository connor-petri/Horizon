use ash::vk;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme};
use gpu_allocator::MemoryLocation;

use crate::vulkan::VulkanContext;

pub struct AllocatedImage {
    pub image:          vk::Image,
    pub image_view:     vk::ImageView,
    pub allocation:     Allocation,
    pub image_extent:   vk::Extent3D,
    pub image_format:   vk::Format,
}

impl AllocatedImage {
    pub fn new(
        context:    &mut VulkanContext,
        format:     vk::Format,
        extent:     vk::Extent3D,
        usage:      vk::ImageUsageFlags,
        aspect:     vk::ImageAspectFlags,
        name:       &str,
    ) -> Self {
        let device = &context.device;
        let allocator = context.allocator.as_mut().expect("Allocator already destroyed");

        let image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(extent)
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage);

        let image = unsafe { device.create_image(&image_info, None) }
            .expect("Failed to create image");

        // Ask how much memory it needs and get it from allocator
        let requirements = unsafe { device.get_image_memory_requirements(image) };
        let allocation = allocator
            .allocate(&AllocationCreateDesc { 
                 name,
                 requirements,
                 location: MemoryLocation::GpuOnly,
                 linear: false,
                 allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            }).expect("Failed to allocate image memory");

        // Attach memory to image
        unsafe { device.bind_image_memory(image, allocation.memory(), allocation.offset()) }
            .expect("Failed to bind image memory");

        // The view, which is what rendering and shaders actually use
        let view_info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(aspect)
                    .level_count(1)
                    .layer_count(1),
            );

        let image_view = unsafe { device.create_image_view(&view_info, None) }
            .expect("Failed to create image view");

        Self {
            image,
            image_view,
            allocation,
            image_extent: extent,
            image_format: format,
        }
    }

    pub fn destroy(self, context: &mut VulkanContext) {
        unsafe {
            context.device.destroy_image_view(self.image_view, None);
            context.device.destroy_image(self.image, None);
        }
        if let Some(allocator) = context.allocator.as_mut() {
            allocator.free(self.allocation).expect("Failed to free image memory");
        }
    }
}

/// Records a command into `command_buffer` that changes `image` from
/// `current_layout` to `new_layout`.
pub fn transition_image(
    device: &ash::Device,
    command_buffer: vk::CommandBuffer,
    image: vk::Image,
    current_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
) {
    let aspect_mask = if new_layout == vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL {
        vk::ImageAspectFlags::DEPTH
    } else {
        vk::ImageAspectFlags::COLOR
    };

    // The whole image: every mip level and every array layer.
    let subresource_range = vk::ImageSubresourceRange::default()
        .aspect_mask(aspect_mask)
        .base_mip_level(0)
        .level_count(vk::REMAINING_MIP_LEVELS)
        .base_array_layer(0)
        .layer_count(vk::REMAINING_ARRAY_LAYERS);

    // ALL_COMMANDS is simple but coarse: it makes the GPU finish everything
    // before the transition. Fine for a few transitions per frame.
    let image_barriers = [vk::ImageMemoryBarrier2::default()
        .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
        .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
        .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
        .dst_access_mask(vk::AccessFlags2::MEMORY_WRITE | vk::AccessFlags2::MEMORY_READ)
        .old_layout(current_layout)
        .new_layout(new_layout)
        .subresource_range(subresource_range)
        .image(image)];

    let dependency_info = vk::DependencyInfo::default().image_memory_barriers(&image_barriers);

    unsafe { device.cmd_pipeline_barrier2(command_buffer, &dependency_info) };
}


pub fn copy_image_to_image(
    device:         &ash::Device,
    command_buffer: vk::CommandBuffer,
    source:         vk::Image,
    destination:    vk::Image,
    src_size:       vk::Extent2D,
    dest_size:      vk::Extent2D,
) {
    let subresource = vk::ImageSubresourceLayers::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .mip_level(0)
        .base_array_layer(0)
        .layer_count(1);

    // Each region is a box given by 2 corners. [0] is the origin which default leaves at (0,0,0), and [1] is the far corner
    let src_offsets = [
        vk::Offset3D::default(),
        vk::Offset3D { x: src_size.width as i32, y: src_size.height as i32, z: 1 },
    ];
    let dest_offsets = [
        vk::Offset3D::default(),
        vk::Offset3D { x: dest_size.width as i32, y: dest_size.height as i32, z: 1 },
    ];

    let regions = [vk::ImageBlit2::default()
        .src_subresource(subresource)
        .src_offsets(src_offsets)
        .dst_subresource(subresource)
        .dst_offsets(dest_offsets)];

    let blit_info = vk::BlitImageInfo2::default()
        .src_image(source)
        .src_image_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
        .dst_image(destination)
        .dst_image_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
        .filter(vk::Filter::LINEAR)
        .regions(&regions);

    unsafe { device.cmd_blit_image2(command_buffer, &blit_info) };
}