use std::ffi::{c_void, CStr};

use ash::{ext, khr, vk};
use gpu_allocator::vulkan::{Allocator, AllocatorCreateDesc};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::Window;

const USE_VALIDATION_LAYERS: bool = cfg!(debug_assertions);
const VALIDATION_LAYER: &CStr = c"VK_LAYER_KHRONOS_validation";

pub struct VulkanContext {
    _entry:                     ash::Entry,
    pub instance:               ash::Instance,
    debug_utils:                ext::debug_utils::Instance,
    debug_messenger:            vk::DebugUtilsMessengerEXT,
    pub surface_loader:         khr::surface::Instance,
    pub surface:                vk::SurfaceKHR,
    pub chosen_gpu:             vk::PhysicalDevice,
    pub device:                 ash::Device,
    pub graphics_queue:         vk::Queue,
    pub graphics_queue_family:  u32,
    pub allocator:              Option<Allocator>,
}

impl VulkanContext {
    pub fn new(window: &Window) -> Self {
        let entry = unsafe { ash::Entry::load() }.expect("Failed to load the Vulkan library");
        let display_handle = window.display_handle().expect("No display handle").as_raw();
        let window_handle = window.window_handle().expect("No window handle").as_raw();

        // ---- vkb::InstanceBuilder ----
        let app_info = vk::ApplicationInfo::default()
            .application_name(c"Horizon Engine")
            .api_version(vk::API_VERSION_1_3);

        // Extensions the window system needs in order to present, plus debug utils.
        let mut extensions = ash_window::enumerate_required_extensions(display_handle)
            .expect("Unsupported window system")
            .to_vec();
        let mut layers = Vec::new();

        // request_validation_layers(): only enable them if they are installed.
        let validation = USE_VALIDATION_LAYERS && validation_layer_available(&entry);
        if USE_VALIDATION_LAYERS && !validation {
            eprintln!("Validation layers requested but not installed; continuing without them");
        }
        if validation {
            extensions.push(ext::debug_utils::NAME.as_ptr());
            layers.push(VALIDATION_LAYER.as_ptr());
        }

        let instance_info = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_extension_names(&extensions)
            .enabled_layer_names(&layers);
        let instance = unsafe { entry.create_instance(&instance_info, None) }
            .expect("Failed to create Vulkan instance");

        // ---- use_default_debug_messenger() ----
        let debug_utils = ext::debug_utils::Instance::new(&entry, &instance);
        let debug_messenger = if validation {
            let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
                .message_severity(
                    vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
                        | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
                )
                .message_type(
                    vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                        | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                        | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
                )
                .pfn_user_callback(Some(debug_callback));
            unsafe { debug_utils.create_debug_utils_messenger(&info, None) }
                .expect("Failed to create debug messenger")
        } else {
            vk::DebugUtilsMessengerEXT::null()
        };

        // ---- SDL_Vulkan_CreateSurface ----
        let surface_loader = khr::surface::Instance::new(&entry, &instance);
        let surface = unsafe {
            ash_window::create_surface(&entry, &instance, display_handle, window_handle, None)
        }
        .expect("Failed to create surface");

        // ---- vkb::PhysicalDeviceSelector ----
        let (chosen_gpu, graphics_queue_family) =
            select_physical_device(&instance, &surface_loader, surface)
                .expect("No GPU supports Vulkan 1.3 with the required features");

        // ---- vkb::DeviceBuilder ----
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default()
            .dynamic_rendering(true)
            .synchronization2(true);
        let mut features12 = vk::PhysicalDeviceVulkan12Features::default()
            .buffer_device_address(true)
            .descriptor_indexing(true);

        let queue_priorities = [1.0];
        let queue_infos = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(graphics_queue_family)
            .queue_priorities(&queue_priorities)];
        let device_extensions = [khr::swapchain::NAME.as_ptr()];

        let device_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_infos)
            .enabled_extension_names(&device_extensions)
            .push_next(&mut features12)
            .push_next(&mut features13);
        let device = unsafe { instance.create_device(chosen_gpu, &device_info, None) }
            .expect("Failed to create logical device");

        // ---- vkbDevice.get_queue(vkb::QueueType::Graphics) ----
        let graphics_queue = unsafe { device.get_device_queue(graphics_queue_family, 0) };

        let allocator = Allocator::new(&AllocatorCreateDesc {
            instance: instance.clone(),
            device: device.clone(),
            physical_device: chosen_gpu,
            debug_settings: Default::default(),
            buffer_device_address: true,
            allocation_sizes: Default::default(),
        })
        .expect("Failed to create allocator");

        Self {
            _entry: entry,
            instance,
            debug_utils,
            debug_messenger,
            surface_loader,
            surface,
            chosen_gpu,
            device,
            graphics_queue,
            graphics_queue_family,
            allocator: Some(allocator),
        }
    }
}

impl Drop for VulkanContext {
    fn drop(&mut self) {
        // Reverse order of creation.
        unsafe {
            self.device.device_wait_idle().ok();
            self.allocator = None;
            self.device.destroy_device(None);
            self.surface_loader.destroy_surface(self.surface, None);
            if self.debug_messenger != vk::DebugUtilsMessengerEXT::null() {
                self.debug_utils
                    .destroy_debug_utils_messenger(self.debug_messenger, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

fn validation_layer_available(entry: &ash::Entry) -> bool {
    let layers = unsafe { entry.enumerate_instance_layer_properties() }.unwrap_or_default();
    layers
        .iter()
        .any(|layer| layer.layer_name_as_c_str() == Ok(VALIDATION_LAYER))
}

/// Returns the best suitable GPU and the index of a queue family on it that
/// can both draw and present to `surface`. Prefers a discrete GPU.
fn select_physical_device(
    instance: &ash::Instance,
    surface_loader: &khr::surface::Instance,
    surface: vk::SurfaceKHR,
) -> Option<(vk::PhysicalDevice, u32)> {
    let devices = unsafe { instance.enumerate_physical_devices() }.ok()?;

    let mut candidates: Vec<(vk::PhysicalDevice, u32, bool)> = Vec::new();
    for device in devices {
        let properties = unsafe { instance.get_physical_device_properties(device) };
        if properties.api_version < vk::API_VERSION_1_3 {
            continue;
        }

        // Must be able to create a swapchain.
        let extensions =
            unsafe { instance.enumerate_device_extension_properties(device) }.unwrap_or_default();
        let has_swapchain = extensions
            .iter()
            .any(|e| e.extension_name_as_c_str() == Ok(khr::swapchain::NAME));
        if !has_swapchain {
            continue;
        }

        // Must support the 1.2 and 1.3 features the guide relies on.
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut features12 = vk::PhysicalDeviceVulkan12Features::default();
        let mut features = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut features12)
            .push_next(&mut features13);
        unsafe { instance.get_physical_device_features2(device, &mut features) };
        let has_features = features13.dynamic_rendering == vk::TRUE
            && features13.synchronization2 == vk::TRUE
            && features12.buffer_device_address == vk::TRUE
            && features12.descriptor_indexing == vk::TRUE;
        if !has_features {
            continue;
        }

        // Needs one queue family that can do graphics and present to our surface.
        let families =
            unsafe { instance.get_physical_device_queue_family_properties(device) };
        let family = families.iter().enumerate().find_map(|(index, family)| {
            let index = index as u32;
            let graphics = family.queue_flags.contains(vk::QueueFlags::GRAPHICS);
            let present = unsafe {
                surface_loader.get_physical_device_surface_support(device, index, surface)
            }
            .unwrap_or(false);
            (graphics && present).then_some(index)
        });

        if let Some(family) = family {
            let discrete = properties.device_type == vk::PhysicalDeviceType::DISCRETE_GPU;
            candidates.push((device, family, discrete));
        }
    }

    candidates
        .iter()
        .find(|c| c.2)
        .or(candidates.first())
        .map(|c| (c.0, c.1))
}

/// Prints validation layer messages to stderr.
unsafe extern "system" fn debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    message_type: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _user_data: *mut c_void,
) -> vk::Bool32 {
    let message = unsafe { CStr::from_ptr((*data).p_message) }.to_string_lossy();
    eprintln!("[{severity:?}][{message_type:?}] {message}");
    vk::FALSE
}
