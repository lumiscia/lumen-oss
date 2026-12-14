//! Build a Vulkan pipeline seed from representative compositions on a deployment GPU.
#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    use anyhow::Context;
    use lumen_engine::{gpu::GpuCompositionRenderer, json};
    use lumen_gpu::{GpuSettings, PipelineCacheMode, wgpu::TextureFormat};
    use std::{env, fs, io::Write};

    let mut args = env::args_os().skip(1);
    let output = args
        .next()
        .context("expected output path and composition files")?;
    anyhow::ensure!(args.len() > 0, "expected at least one composition");
    let settings = GpuSettings {
        pipeline_cache: PipelineCacheMode::Collect,
        ..GpuSettings::from_env()
    };
    let mut renderer = pollster::block_on(GpuCompositionRenderer::new_with_settings(&settings))?;
    for path in args {
        let scene = json::parse(&fs::read_to_string(path)?)?;
        renderer.compile(&scene)?;
        renderer.compile_with_output_format(&scene, TextureFormat::Rgba16Float)?;
    }
    let data = renderer
        .gpu_renderer()
        .pipeline_cache_data()
        .context("no Vulkan pipeline cache")?;
    fs::File::create_new(output)?.write_all(&data)?;
    eprintln!(
        "wrote {} bytes for {:?}",
        data.len(),
        renderer.gpu_renderer().adapter_info()
    );
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("pipeline cache generation requires Linux Vulkan")
}
