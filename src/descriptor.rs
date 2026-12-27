use ash::{vk, Device};

pub struct DescriptorLayoutBuilder {
    pub bindings:       Vec<vk::DescriptorSetLayoutBinding<'static>>,
}


impl DescriptorLayoutBuilder {
    pub fn new() -> Self {
        Self { bindings: Vec::new() }
    }

    pub fn add_binding(&mut self, binding: u32, descriptor_type: vk::DescriptorType) {
        let new_binding = vk::DescriptorSetLayoutBinding::default()
            .binding(binding)
            .descriptor_count(1)
            .descriptor_type(descriptor_type);

        self.bindings.push(new_binding);
    }

    pub fn clear(&mut self) {
        self.bindings.clear();
    }

    pub fn build(
        &mut self,
        device:         &Device,
        shader_stages:  vk::ShaderStageFlags
    ) -> vk::DescriptorSetLayout {
        for binding in &mut self.bindings {
            binding.stage_flags |= shader_stages;
        }

        let info = vk::DescriptorSetLayoutCreateInfo::default()
            .bindings(&self.bindings)
            .flags(vk::DescriptorSetLayoutCreateFlags::empty());

        unsafe { device.create_descriptor_set_layout(&info, None) }
            .expect("Failed to create descriptor set layout")
    }
}

/// Allocator

pub struct PoolSizeRatio {
    pub descriptor_type:    vk::DescriptorType,
    pub ratio:              f32,
}

pub struct DescriptorAllocator {
    pub pool: vk::DescriptorPool,
}


impl DescriptorAllocator {
    pub fn new(device: &Device, max_sets: u32, pool_ratios: &[PoolSizeRatio]) -> Self {
        let pool_sizes: Vec<vk::DescriptorPoolSize> = pool_ratios
            .iter()
            .map(|ratio| {
                vk::DescriptorPoolSize::default()
                    .ty(ratio.descriptor_type)
                    .descriptor_count((ratio.ratio * max_sets as f32) as u32)
            })
            .collect();

        let pool_info = vk::DescriptorPoolCreateInfo::default()
            .flags(vk::DescriptorPoolCreateFlags::empty())
            .max_sets(max_sets)
            .pool_sizes(&pool_sizes);

        let pool = unsafe { device.create_descriptor_pool(&pool_info, None) }
            .expect("Failed to create descriptor pool");

        Self { pool }
    }

    pub fn clear_descriptors(&self, device: &Device) {
        unsafe { device.reset_descriptor_pool(self.pool, vk::DescriptorPoolResetFlags::empty()) }
            .expect("Failed to reset descriptor pool");
    }

    pub fn destroy_pool(&self, device: &Device) {
        unsafe { device.destroy_descriptor_pool(self.pool, None) };
    }

    pub fn allocate(&self, device: &Device, layout: vk::DescriptorSetLayout) -> vk::DescriptorSet {
        let layouts = [layout];
        let alloc_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(self.pool)
            .set_layouts(&layouts);

        unsafe { device.allocate_descriptor_sets(&alloc_info) }
            .expect("Failed to allocate descriptor set")[0]
    }
}

