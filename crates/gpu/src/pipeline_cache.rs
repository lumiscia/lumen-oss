//! Vulkan pipeline data generated offline by a trusted build of Lumen.
use std::{env, fs, io::Read, path::Path, sync::Arc};

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};

use crate::Renderer;

/// An empty cache collects built-in pipelines for export. A loaded seed belongs to one
/// deployment and never comes from a composition or an asset.
#[derive(Clone, Default)]
pub struct PipelineSeed(Option<Arc<[u8]>>);

impl std::fmt::Debug for PipelineSeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipelineSeed")
            .field("bytes", &self.0.as_deref().map_or(0, <[u8]>::len))
            .finish()
    }
}

impl PipelineSeed {
    pub(crate) fn from_env() -> Option<Self> {
        let path = env::var_os("LUMEN_PIPELINE_CACHE")?;
        match Self::load(Path::new(&path)) {
            Ok(seed) => Some(seed),
            Err(error) => {
                tracing::warn!(target: "lumen_gpu", %error, "ignoring Vulkan pipeline seed");
                None
            }
        }
    }

    fn load(path: &Path) -> Result<Self> {
        let digest = env::var("LUMEN_PIPELINE_CACHE_SHA256")
            .context("missing LUMEN_PIPELINE_CACHE_SHA256")?;
        ensure!(
            fs::metadata(path)?.is_file(),
            "expected a regular pipeline seed file"
        );
        Self::read(fs::File::open(path)?, &digest)
    }

    fn read(file: impl Read, digest: &str) -> Result<Self> {
        const LIMIT: u64 = 32 * 1024 * 1024;
        let mut data = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut data)?;
        ensure!(
            !data.is_empty() && data.len() as u64 <= LIMIT,
            "invalid pipeline seed size"
        );
        ensure!(
            format!("{:x}", Sha256::digest(&data)) == digest,
            "pipeline seed checksum mismatch"
        );
        Ok(Self(Some(data.into())))
    }

    pub(crate) async fn open(
        &self,
        device: &wgpu::Device,
    ) -> Result<Option<wgpu::PipelineCache>, wgpu::Error> {
        if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
            return Ok(None);
        }
        let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        // SAFETY: The deployment pins the digest of a trusted wgpu get_data() export.
        // A fresh cache has no initial bytes. wgpu checks adapter and driver compatibility.
        let cache = unsafe {
            device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                label: Some("Lumen built-in pipelines"),
                data: self.0.as_deref(),
                fallback: false,
            })
        };
        let invalid = validation.pop().await;
        let failed = internal.pop().await;
        if let Some(error) = memory.pop().await.or(failed) {
            return Err(error);
        }
        if let Some(error) = invalid {
            tracing::warn!(target: "lumen_gpu", %error, "incompatible Vulkan pipeline seed");
            return Ok(None);
        }
        tracing::info!(target: "lumen_gpu", seeded = self.0.is_some(), "opened Vulkan pipeline cache");
        Ok(Some(cache))
    }
}

impl Renderer {
    /// Exports the current wgpu pipeline cache for use in a compatible deployment.
    pub fn pipeline_cache_data(&self) -> Option<Vec<u8>> {
        self.pipeline_cache.as_ref()?.get_data()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GpuSettings;

    #[test]
    fn a_seed_requires_the_pinned_export_and_reopens_on_the_same_device() {
        let settings = GpuSettings {
            pipeline_seed: Some(PipelineSeed::default()),
            ..GpuSettings::default()
        };
        let renderer = pollster::block_on(Renderer::new_with_settings(&settings)).unwrap();
        if !renderer
            .device
            .features()
            .contains(wgpu::Features::PIPELINE_CACHE)
        {
            return;
        }
        let data = renderer.pipeline_cache_data().unwrap();
        let digest = format!("{:x}", Sha256::digest(&data));
        assert!(PipelineSeed::read(&data[..data.len() - 1], &digest).is_err());
        let seed = PipelineSeed::read(data.as_slice(), &digest).unwrap();
        assert!(
            pollster::block_on(seed.open(&renderer.device))
                .unwrap()
                .is_some()
        );
    }
}
