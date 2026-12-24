use ash::vk;

use crate::vulkan::VulkanContext;


const FRAME_OVERLAP: u32 = 2;

pub struct FrameData {
    pub command_pool:   vk::CommandPool,
    pub command_buffer: vk::CommandBuffer,
}

impl FrameData {
    pub fn new(context: &VulkanContext) -> Self {
        // A pool for commands submitted to the graphics queue. The flag lets us
        // reset and re-record its command buffer every frame.
        let pool_info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
            .queue_family_index(context.graphics_queue_family);
        let command_pool = unsafe { context.device.create_command_pool(&pool_info, None) }
            .expect("Failed to create command pool");

        // Allocate the one command buffer this frame records into.
        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let command_buffer = unsafe { context.device.allocate_command_buffers(&alloc_info) }
            .expect("Failed to allocate command buffer")[0];

        Self {
            command_pool,
            command_buffer,
        }
    }

    /// Must be called before the device is destroyed.
    pub fn destroy(&mut self, device: &ash::Device) {
        // Destroying the pool also frees the command buffer allocated from it.
        unsafe { device.destroy_command_pool(self.command_pool, None) };
        self.command_pool = vk::CommandPool::null();
        self.command_buffer = vk::CommandBuffer::null();
    }
}