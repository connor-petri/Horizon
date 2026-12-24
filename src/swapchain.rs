use ash::{khr, vk};

use crate::vulkan::VulkanContext;


pub struct SwapChain {
    loader:             khr::swapchain::Device,
    pub swapchain:      vk::SwapchainKHR,
    pub format:         vk::Format,
    pub extent:         vk::Extent2D,
    pub images:         Vec<vk::Image>,
    pub image_views:    Vec<vk::ImageView>,
}


impl SwapChain {
    pub fn new(context: &VulkanContext, width: u32, height: u32) -> Self {
        let loader = khr::swapchain::Device::new(&context.instance, &context.device);

        let capabilities = unsafe {
            context.surface_loader.get_physical_device_surface_capabilities(
                context.chosen_gpu,
                context.surface,
            ).expect("Failed to get surface capabilities")
        };

        let formats = unsafe {
            context.surface_loader.get_physical_device_surface_formats(
                context.chosen_gpu,
                context.surface,
            ).expect("Failed to get surface formats")
        };

        let surface_format = formats.
                            iter()
                            .copied()
                            .find(|f| { 
                                f.format == vk::Format::B8G8R8A8_UNORM && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
                            })
                            .unwrap_or(formats[0]);
        
        let extent = if capabilities.current_extent.width != u32::MAX {
            capabilities.current_extent
        } else {
            vk::Extent2D {
                width: width.clamp(capabilities.min_image_extent.width, capabilities.max_image_extent.width),
                height: height.clamp(capabilities.min_image_extent.height, capabilities.max_image_extent.height),
            }
        };

        let mut image_count = capabilities.min_image_count + 1;
        if capabilities.max_image_count > 0 {
            image_count = image_count.min(capabilities.max_image_count);
        }

        let swapchain_info = vk::SwapchainCreateInfoKHR::default()
            .surface(context.surface)
            .min_image_count(image_count)
            .image_format(surface_format.format)
            .image_color_space(surface_format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_DST)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(capabilities.current_transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
            .present_mode(vk::PresentModeKHR::FIFO)
            .clipped(true);

         let swapchain = unsafe { loader.create_swapchain(&swapchain_info, None) }
        .expect("Failed to create swapchain");

        // The swapchain owns its images; we only fetch them.
        let images = unsafe { loader.get_swapchain_images(swapchain) }
            .expect("Failed to get swapchain images");

        // One view per image; views are ours to create and destroy.
        let image_views = images
            .iter()
            .map(|&image| {
                let view_info = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(surface_format.format)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .level_count(1)
                            .layer_count(1),
                    );
                unsafe { context.device.create_image_view(&view_info, None) }
                    .expect("Failed to create swapchain image view")
            })
            .collect();

        Self {
            loader,
            swapchain,
            format: surface_format.format,
            extent,
            images,
            image_views,
        }
    }

    pub fn destroy(&mut self, device: &ash::Device) {
        unsafe {
            for &view in &self.image_views {
                device.destroy_image_view(view, None);
            }
            self.loader.destroy_swapchain(self.swapchain, None);
        }
        self.image_views.clear();
        self.images.clear();
        self.swapchain = vk::SwapchainKHR::null();
    }
}