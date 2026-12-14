#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Mutex, PoisonError};
use std::{env, sync::Arc};

use crate::FrameError;

#[cfg(not(target_arch = "wasm32"))]
use anyhow::anyhow;
use anyhow::{Context, Result};

#[cfg(not(target_arch = "wasm32"))]
use crate::Size;

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    adapter_info: Option<wgpu::AdapterInfo>,
    #[cfg(all(target_os = "linux", feature = "pipeline-cache"))]
    pub(crate) pipeline_cache: Option<wgpu::PipelineCache>,
}

#[derive(Debug, Clone)]
pub struct ExternalTexture {
    texture: Arc<wgpu::Texture>,
}

impl ExternalTexture {
    /// Wraps `texture` as a render target.
    pub fn new(texture: Arc<wgpu::Texture>) -> Self {
        Self { texture }
    }

    pub fn from_texture(texture: wgpu::Texture) -> Self {
        Self::new(Arc::new(texture))
    }

    pub fn texture_arc(&self) -> Arc<wgpu::Texture> {
        Arc::clone(&self.texture)
    }
}

#[derive(Debug, Clone)]
pub struct SubmittedExternalTexture {
    submission: wgpu::SubmissionIndex,
    texture: Arc<wgpu::Texture>,
}

impl SubmittedExternalTexture {
    pub fn new(submission: wgpu::SubmissionIndex, texture: Arc<wgpu::Texture>) -> Self {
        Self {
            submission,
            texture,
        }
    }

    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    pub fn wait(&self, device: &wgpu::Device) -> Result<()> {
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(self.submission.clone()),
                timeout: None,
            })
            .context("wait for external texture submission")?;
        Ok(())
    }
}

/// How a [`Renderer`] picks its wgpu instance and adapter.
///
/// [`GpuSettings::default`] reads no environment variables, so a library embedding Lumen chooses
/// these itself. [`GpuSettings::from_env`] is for binaries.
#[derive(Debug, Clone)]
pub struct GpuSettings {
    pub backends: wgpu::Backends,
    pub flags: wgpu::InstanceFlags,
    pub backend_options: wgpu::BackendOptions,
    pub power_preference: wgpu::PowerPreference,
    pub force_fallback_adapter: bool,
    #[cfg(all(target_os = "linux", feature = "pipeline-cache"))]
    pub pipeline_cache: crate::PipelineCacheMode,
}

impl Default for GpuSettings {
    /// Every backend, the high-performance adapter and no fallback adapter. HAL labels are
    /// discarded: concurrent devices from separate instances crash inside the Vulkan loader in
    /// `vkSetDebugUtilsObjectNameEXT` more often with them
    /// (https://github.com/gfx-rs/wgpu/issues/5270).
    fn default() -> Self {
        Self {
            backends: wgpu::Backends::default(),
            flags: wgpu::InstanceFlags::default() | wgpu::InstanceFlags::DISCARD_HAL_LABELS,
            backend_options: wgpu::BackendOptions::default(),
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            #[cfg(all(target_os = "linux", feature = "pipeline-cache"))]
            pipeline_cache: crate::PipelineCacheMode::Disabled,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(PartialEq, Eq)]
struct InstanceKey {
    backends: wgpu::Backends,
    flags: wgpu::InstanceFlags,
    backend_options: String,
}

#[cfg(not(target_arch = "wasm32"))]
static INSTANCES: Mutex<Vec<(InstanceKey, wgpu::Instance)>> = Mutex::new(Vec::new());

impl GpuSettings {
    /// The defaults, overridden by wgpu's environment variables (`WGPU_BACKEND`,
    /// `WGPU_POWER_PREF`, ...) and `LUMEN_GPU_FORCE_FALLBACK_ADAPTER`. Set `WGPU_DISCARD_HAL_LABELS=0`
    /// to keep resource names in GPU captures.
    pub fn from_env() -> Self {
        let descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        let mut flags = descriptor.flags;
        if std::env::var_os("WGPU_DISCARD_HAL_LABELS").is_none() {
            flags |= wgpu::InstanceFlags::DISCARD_HAL_LABELS;
        }
        Self {
            backends: descriptor.backends,
            flags,
            backend_options: descriptor.backend_options,
            power_preference: wgpu::PowerPreference::from_env()
                .unwrap_or(wgpu::PowerPreference::HighPerformance),
            force_fallback_adapter: env_flag("LUMEN_GPU_FORCE_FALLBACK_ADAPTER"),
            #[cfg(all(target_os = "linux", feature = "pipeline-cache"))]
            pipeline_cache: crate::PipelineCacheMode::from_env(),
        }
    }

    pub(crate) async fn open<T>(
        &self,
        create: impl AsyncFn(&Self) -> Result<(Renderer, T)>,
    ) -> Result<(Renderer, T)> {
        let opened = create(self).await?;
        #[cfg(all(target_os = "linux", feature = "pipeline-cache"))]
        if self.pipeline_cache.is_enabled() {
            let (mut renderer, extra) = opened;
            match self.pipeline_cache.open(&renderer.device).await {
                Ok(cache) => {
                    renderer.pipeline_cache = cache;
                    return Ok((renderer, extra));
                }
                Err(error) => {
                    // A failed allocation invalidates the device, including shared video handles.
                    drop((extra, renderer));
                    tracing::warn!(target: "lumen_gpu", %error, "retrying without Vulkan pipeline cache");
                    return create(&Self {
                        pipeline_cache: crate::PipelineCacheMode::Disabled,
                        ..self.clone()
                    })
                    .await;
                }
            }
        }
        Ok(opened)
    }

    pub(crate) fn required_features(&self, _adapter: &wgpu::Adapter) -> wgpu::Features {
        #[cfg(all(target_os = "linux", feature = "pipeline-cache"))]
        if self.pipeline_cache.is_enabled() {
            return _adapter.features() & wgpu::Features::PIPELINE_CACHE;
        }
        wgpu::Features::empty()
    }

    pub(crate) fn instance_descriptor(&self) -> wgpu::InstanceDescriptor {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = self.backends;
        descriptor.flags = self.flags;
        descriptor.backend_options = self.backend_options.clone();
        descriptor
    }

    /// A [`wgpu::Instance`] for `backends` and these instance settings, kept for the process
    /// lifetime on native targets so Vulkan's loader does not repeatedly `dlopen`/`dlclose` GPU
    /// driver libraries across renders (which stops working after ~26 rounds on Linux/NVIDIA).
    pub(crate) fn instance(&self, backends: wgpu::Backends) -> wgpu::Instance {
        let mut descriptor = self.instance_descriptor();
        descriptor.backends = backends;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let key = InstanceKey {
                backends: descriptor.backends,
                flags: descriptor.flags,
                backend_options: format!("{:?}", descriptor.backend_options),
            };
            let mut instances = INSTANCES.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((_, instance)) = instances.iter().find(|(existing, _)| *existing == key) {
                return instance.clone();
            }
            let instance = wgpu::Instance::new(descriptor);
            instances.push((key, instance.clone()));
            instance
        }
        #[cfg(target_arch = "wasm32")]
        {
            wgpu::Instance::new(descriptor)
        }
    }

    pub(crate) fn adapter_options(&self) -> wgpu::RequestAdapterOptions<'static, 'static> {
        wgpu::RequestAdapterOptions {
            power_preference: self.power_preference,
            compatible_surface: None,
            force_fallback_adapter: self.force_fallback_adapter,
            apply_limit_buckets: false,
        }
    }

    /// The adapter `instance`, made with `backends`, picks for these settings. wgpu only logs why
    /// a backend's instance failed, so when Vulkan was asked for and no adapter is found, the
    /// error, which starts with `context`, also says what a Vulkan instance of its own reports.
    pub(crate) async fn request_adapter(
        &self,
        instance: &wgpu::Instance,
        backends: wgpu::Backends,
        context: &str,
    ) -> Result<wgpu::Adapter> {
        let error = match instance.request_adapter(&self.adapter_options()).await {
            Ok(adapter) => return Ok(adapter),
            Err(error) => anyhow::Error::new(error),
        };
        #[cfg(target_os = "linux")]
        if backends.contains(wgpu::Backends::VULKAN) {
            let vulkan = self.vulkan_instance_report();
            return Err(error.context(format!("{context} ({vulkan})")));
        }
        let _ = backends;
        Err(error.context(context.to_owned()))
    }

    /// Opens a Vulkan instance with these settings and says why it failed, or which devices it
    /// lists.
    #[cfg(target_os = "linux")]
    fn vulkan_instance_report(&self) -> String {
        use wgpu_hal::Instance as _;

        let desc = wgpu_hal::InstanceDescriptor {
            name: "lumen",
            flags: self.flags,
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            backend_options: self.backend_options.clone(),
            telemetry: None,
            display: None,
        };
        // SAFETY: The descriptor has no display handle, and the instance is dropped here.
        match unsafe { wgpu_hal::vulkan::Instance::init(&desc) } {
            Err(error) => format!(
                "a Vulkan instance failed to open: {:#}",
                anyhow::Error::new(error)
            ),
            Ok(instance) => {
                // SAFETY: There is no surface to check the adapters against.
                let adapters = unsafe { instance.enumerate_adapters(None) };
                if adapters.is_empty() {
                    return "a Vulkan instance opened but lists no usable device".to_owned();
                }
                let names: Vec<_> = adapters
                    .iter()
                    .map(|adapter| {
                        format!("{} ({:?})", adapter.info.name, adapter.info.device_type)
                    })
                    .collect();
                format!("a Vulkan instance opened and lists {}", names.join(", "))
            }
        }
    }
}

impl Renderer {
    /// Creates a renderer with [`GpuSettings::from_env`].
    pub async fn new() -> Result<Self> {
        Self::new_with_settings(&GpuSettings::from_env()).await
    }

    /// Creates a renderer that reads no environment variables.
    pub async fn new_with_settings(settings: &GpuSettings) -> Result<Self> {
        Ok(settings.open(Self::open_device).await?.0)
    }

    async fn open_device(settings: &GpuSettings) -> Result<(Self, ())> {
        let backends = settings.backends;
        let instance = settings.instance(backends);
        let adapter = settings
            .request_adapter(&instance, backends, "no compatible wgpu adapter")
            .await?;
        let adapter_info = adapter.get_info();
        tracing::info!(
            target: "lumen_gpu",
            adapter = %adapter_info.name,
            backend = ?adapter_info.backend,
            device_type = ?adapter_info.device_type,
            vendor = adapter_info.vendor,
            device = adapter_info.device,
            driver = %adapter_info.driver,
            driver_info = %adapter_info.driver_info,
            "selected wgpu adapter"
        );
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: adapter.limits(),
                required_features: settings.required_features(&adapter),
                ..Default::default()
            })
            .await
            .context("create wgpu device")?;
        Ok((
            Self::from_device_with_adapter_info(device, queue, Some(adapter_info)),
            (),
        ))
    }

    pub fn from_device(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self::from_device_with_adapter_info(device, queue, None)
    }

    pub fn from_device_with_adapter_info(
        device: wgpu::Device,
        queue: wgpu::Queue,
        adapter_info: Option<wgpu::AdapterInfo>,
    ) -> Self {
        Self {
            device,
            queue,
            adapter_info,
            #[cfg(all(target_os = "linux", feature = "pipeline-cache"))]
            pipeline_cache: None,
        }
    }

    /// `None` for a device created outside this crate.
    pub fn adapter_info(&self) -> Option<&wgpu::AdapterInfo> {
        self.adapter_info.as_ref()
    }

    /// Copies the `size` texels at the origin of an `Rgba8` `texture` to the CPU, blocking until
    /// the copy completes. Rows are tightly packed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_texture_rgba8(&self, texture: &wgpu::Texture, size: Size) -> Result<Vec<u8>> {
        let row = size.width as usize * 4;
        let padded_row = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("lumen readback"),
            size: (padded_row * size.height as usize).max(1) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("lumen readback encoder"),
            });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row as u32),
                    rows_per_image: Some(size.height),
                },
            },
            size.as_extent(),
        );
        self.queue.submit([encoder.finish()]);

        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .context("GPU readback poll failed")?;
        receiver
            .recv()
            .map_err(|_| anyhow!("GPU readback callback closed"))?
            .context("GPU readback map failed")?;
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .context("GPU readback map range failed")?;
        let mut pixels = Vec::with_capacity(row * size.height as usize);
        for padded in mapped.chunks(padded_row) {
            pixels.extend_from_slice(&padded[..row]);
        }
        Ok(pixels)
    }

    /// Copies all of `source` to the origin of `destination`.
    pub fn copy_texture_to_external(
        &self,
        source: &wgpu::Texture,
        destination: &wgpu::Texture,
    ) -> wgpu::SubmissionIndex {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("lumen-gpu external texture copy"),
            });
        encoder.copy_texture_to_texture(
            source.as_image_copy(),
            destination.as_image_copy(),
            source.size(),
        );
        self.queue.submit([encoder.finish()])
    }
}

/// Captures wgpu validation errors raised on this thread, which native wgpu would otherwise panic on.
///
/// Browser WebGPU only resolves error scopes asynchronously, so there the scope is not pushed and the
/// browser reports errors as uncaptured.
pub(crate) struct ValidationScope {
    #[cfg(not(target_arch = "wasm32"))]
    guard: wgpu::ErrorScopeGuard,
    /// Internal errors too, for a user's shader, whose failure in the device's shader compiler is
    /// the shader's error rather than the engine's.
    #[cfg(not(target_arch = "wasm32"))]
    internal: Option<wgpu::ErrorScopeGuard>,
}

impl ValidationScope {
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
    pub(crate) fn push(device: &wgpu::Device) -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            guard: device.push_error_scope(wgpu::ErrorFilter::Validation),
            #[cfg(not(target_arch = "wasm32"))]
            internal: None,
        }
    }

    /// A scope that also catches internal errors, for building a user's shader.
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
    pub(crate) fn push_for_user_shader(device: &wgpu::Device) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let internal = Some(device.push_error_scope(wgpu::ErrorFilter::Internal));
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            guard: device.push_error_scope(wgpu::ErrorFilter::Validation),
            #[cfg(not(target_arch = "wasm32"))]
            internal,
        }
    }

    pub(crate) fn finish(self) -> Result<(), FrameError> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::{
                future::Future,
                task::{Context, Poll, Waker},
            };
            // wgpu-core resolves a pop immediately.
            let popped = |guard: wgpu::ErrorScopeGuard| {
                let mut pop = std::pin::pin!(guard.pop());
                match pop.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                    Poll::Ready(error) => error,
                    Poll::Pending => None,
                }
            };
            // Scopes pop in the reverse of the order they were pushed.
            let validation = popped(self.guard);
            let internal = self.internal.and_then(popped);
            if let Some(error) = validation {
                return Err(FrameError::Device(format!(
                    "GPU validation failed: {error}"
                )));
            }
            if let Some(error) = internal {
                return Err(FrameError::Device(format!(
                    "the GPU's shader compiler failed: {error}"
                )));
            }
        }
        Ok(())
    }
}

pub(crate) fn env_flag(name: &str) -> bool {
    env::var(name)
        .map(|value| {
            matches!(
                value.to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_pick_the_high_performance_adapter_and_discard_hal_labels() {
        let settings = GpuSettings::default();
        assert_eq!(
            settings.power_preference,
            wgpu::PowerPreference::HighPerformance
        );
        assert!(!settings.force_fallback_adapter);
        assert!(
            settings
                .instance_descriptor()
                .flags
                .contains(wgpu::InstanceFlags::DISCARD_HAL_LABELS)
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn instance_cache_reuses_matching_settings_and_separates_distinct_flags() {
        let count_empty = || {
            INSTANCES
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .filter(|(key, _)| key.backends == wgpu::Backends::empty())
                .count()
        };
        let settings = GpuSettings::default();
        let _first = settings.instance(wgpu::Backends::empty());
        let after_first = count_empty();
        let _second = settings.instance(wgpu::Backends::empty());
        let after_second = count_empty();
        assert_eq!(after_first, after_second);

        let other = GpuSettings {
            flags: wgpu::InstanceFlags::empty(),
            ..settings
        };
        let _third = other.instance(wgpu::Backends::empty());
        let after_third = count_empty();
        assert_eq!(after_third, after_second + 1);
    }
}
