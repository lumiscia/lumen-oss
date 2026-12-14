//! Vulkan pipeline data generated offline by a trusted build of Lumen.
use std::{env, fs, io::Read, path::Path, sync::Arc};

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};

use crate::Renderer;

/// Trusted Vulkan pipeline cache bytes whose SHA-256 matched the deployment's pinned digest.
#[derive(Clone)]
pub struct PipelineSeed(Arc<[u8]>);

impl std::fmt::Debug for PipelineSeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PipelineSeed({} bytes)", self.0.len())
    }
}

/// How the renderer uses a Vulkan pipeline cache.
#[derive(Clone, Default)]
pub enum PipelineCacheMode {
    #[default]
    Disabled,
    /// An empty cache that collects built-in pipelines for export.
    Collect,
    /// A trusted export for one deployment, which never comes from a composition or an asset.
    Seeded(PipelineSeed),
}

impl std::fmt::Debug for PipelineCacheMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disabled => f.write_str("Disabled"),
            Self::Collect => f.write_str("Collect"),
            Self::Seeded(seed) => write!(f, "Seeded({} bytes)", seed.0.len()),
        }
    }
}

impl PipelineCacheMode {
    /// A seed at `LUMEN_PIPELINE_CACHE` whose SHA-256 is `LUMEN_PIPELINE_CACHE_SHA256`, or
    /// disabled without one.
    pub(crate) fn from_env() -> Self {
        let Some(path) = env::var_os("LUMEN_PIPELINE_CACHE") else {
            return Self::Disabled;
        };
        let seed = env::var("LUMEN_PIPELINE_CACHE_SHA256")
            .context("missing LUMEN_PIPELINE_CACHE_SHA256")
            .and_then(|digest| load(Path::new(&path), &digest));
        match seed {
            Ok(data) => Self::Seeded(PipelineSeed(data)),
            Err(error) => {
                tracing::warn!(target: "lumen_gpu", %error, "ignoring Vulkan pipeline seed");
                Self::Disabled
            }
        }
    }

    pub(crate) fn is_enabled(&self) -> bool {
        !matches!(self, Self::Disabled)
    }

    pub(crate) async fn open(
        &self,
        device: &wgpu::Device,
    ) -> Result<Option<wgpu::PipelineCache>, wgpu::Error> {
        let data = match self {
            Self::Disabled => return Ok(None),
            Self::Collect => None,
            Self::Seeded(seed) => Some(&*seed.0),
        };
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
                data,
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
        tracing::info!(target: "lumen_gpu", seeded = data.is_some(), "opened Vulkan pipeline cache");
        Ok(Some(cache))
    }
}

fn load(path: &Path, digest: &str) -> Result<Arc<[u8]>> {
    ensure!(
        fs::metadata(path)?.is_file(),
        "expected a regular pipeline seed file"
    );
    read(fs::File::open(path)?, digest)
}

fn read(file: impl Read, digest: &str) -> Result<Arc<[u8]>> {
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
    Ok(data.into())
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
            pipeline_cache: PipelineCacheMode::Collect,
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
        assert!(read(&data[..data.len() - 1], &digest).is_err());
        let seed = PipelineCacheMode::Seeded(PipelineSeed(read(data.as_slice(), &digest).unwrap()));
        assert!(
            pollster::block_on(seed.open(&renderer.device))
                .unwrap()
                .is_some()
        );
    }
}
