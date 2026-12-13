use std::{fs, path::Path, time::Duration};

use anyhow::{Context, Result};
use clap::Parser;
use lumen_engine::render::{
    CancelToken, CheckReport, ImageRender, LocalMediaStore, NodeTiming, RenderOutput,
    RenderProgress, RenderReport, VideoRender,
};
use lumen_engine::{
    composition::Composition,
    diagnostic::{Diagnostic, Severity},
    media::{AssetKind, MediaStore},
};
use lumen_ffmpeg::VideoEncoderChoice;
use tracing_subscriber::EnvFilter;

mod args;
mod interrupt;
mod output_plan;
mod partial;
mod preview;

use args::{CheckArgs, Cli, Command, Format, RenderArgs, SourceArgs};
use output_plan::{Files, OutputPlan};
use partial::render_to_partial;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("lumen_engine=warn")),
        )
        .with_writer(std::io::stderr)
        .init();
    lumen_ffmpeg::raise_open_file_limit();
    let result = match Cli::parse().command {
        Command::Check(args) => check(&args),
        Command::Render(args) => run(&args).map(|()| true),
        Command::Preview(args) => preview::preview(&args).map(|()| true),
    };
    match result {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(error) => {
            interrupt::end_like_the_signal();
            eprintln!("{}", failure_line(&error));
            std::process::exit(1);
        }
    }
}

/// What a failed run prints: a composition that didn't load gives each of its errors as `check`
/// does, and any other failure the engine's diagnostic code, when the engine failed, and the
/// whole chain of causes.
fn failure_line(error: &anyhow::Error) -> String {
    let parse = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<lumen_engine::json::ParseError>());
    if let Some(parse) = parse {
        let mut lines: Vec<String> = parse.diagnostics().iter().map(diagnostic_line).collect();
        lines.push(format!("lumen failed: {error}"));
        return lines.join("\n");
    }
    let engine = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<lumen_engine::error::LumenError>());
    match engine {
        Some(engine) => format!("lumen failed ({}): {error:#}", engine.code()),
        None => format!("lumen failed: {error:#}"),
    }
}

/// Prints what is wrong with the composition, and whether it renders.
fn check(args: &CheckArgs) -> Result<bool> {
    let raw = args.source.read_composition()?;
    let media_store = args.source.media_store()?.explaining_missing_sources();
    let known_font = |family: &str| media_store.resolve(family, AssetKind::Font).is_ok();
    let checked = lumen_engine::json::read_document(&raw).and_then(|root| {
        let composition = lumen_engine::json::parse_value_with_store(&root, &media_store)?;
        Ok(lumen_engine::json::check_composition(
            &composition,
            &root,
            Some(&known_font),
            Some(&media_store),
        ))
    });
    let report = CheckReport::new(checked.unwrap_or_else(|error| error.into_diagnostics()));
    let diagnostics = &report.diagnostics;
    match args.format {
        Format::Json => println!("{}", serde_json::to_string(&report)?),
        Format::Text => {
            for diagnostic in diagnostics {
                println!("{}", diagnostic_line(diagnostic));
            }
            let errors = diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.is_error())
                .count();
            println!(
                "{}: {errors} errors, {} warnings",
                args.source.composition_name(),
                diagnostics.len() - errors
            );
        }
    }
    Ok(report.ok)
}

fn diagnostic_line(diagnostic: &Diagnostic) -> String {
    let severity = match diagnostic.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    let path = if diagnostic.path.is_empty() {
        "/"
    } else {
        &diagnostic.path
    };
    format!(
        "{severity} {} at {path}: {}",
        diagnostic.code, diagnostic.message
    )
}

fn print_warnings(diagnostics: &[Diagnostic]) {
    for diagnostic in diagnostics {
        eprintln!("{}", diagnostic_line(diagnostic));
    }
}

fn run(args: &RenderArgs) -> Result<()> {
    let plan = args.plan()?;
    let composition = load_composition(&args.source, true)?;
    let render_plan = args.render_plan(&plan.output, &composition)?;
    let media_store = args
        .source
        .scaled_media_store(args.scale)?
        .explaining_missing_sources();
    let cancel = interrupt::cancel_on_signals();

    if let Some(choice) = render_plan.encoder {
        return render_to_partial(&args.output, |partial| {
            render_video(
                &composition,
                media_store,
                partial,
                choice,
                &plan.output,
                cancel,
                args.max_text_glyphs,
                args.profile_nodes,
            )
        });
    }
    render_images(
        &composition,
        media_store,
        &args.output,
        &plan,
        cancel,
        args.max_text_glyphs,
        args.profile_nodes,
    )
}

/// Load the composition and its metadata. Only render reports document warnings.
fn load_composition(source: &SourceArgs, warn: bool) -> Result<Composition> {
    use lumen_engine::json;

    let raw = source.read_composition()?;
    let media_store = source.media_store()?.explaining_missing_sources();
    json::read_document(&raw)
        .and_then(|root| {
            let composition = json::parse_value_with_store(&root, &media_store)?;
            if warn {
                print_warnings(&json::check_composition(&composition, &root, None, None));
            }
            Ok(composition)
        })
        .with_context(|| format!("failed to parse composition {}", source.composition_name()))
}

/// Writes each frame of the render as a file: the output path for a still, and for a sequence the
/// output's name with the frame's number in the pattern. Each file is written beside its name and
/// moved into place.
fn render_images(
    composition: &Composition,
    media_store: LocalMediaStore,
    output: &Path,
    plan: &OutputPlan,
    cancel: CancelToken,
    max_text_glyphs: u32,
    profile_nodes: bool,
) -> Result<()> {
    let mut render = ImageRender::open(composition, media_store, &plan.output, cancel)?;
    render.set_max_text_glyphs(max_text_glyphs as usize);
    render.set_profile_nodes(profile_nodes);
    let last_frame = render.frames().end - 1;
    if let Some(frames) = &plan.only {
        render.render_only(frames.clone())?;
    }
    let directory = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    if let Some(directory) = directory {
        fs::create_dir_all(directory)
            .with_context(|| format!("failed to create output dir {}", directory.display()))?;
    }
    let report = render.run(
        &mut |image| {
            let path = plan.file_path(output, image.frame, composition);
            render_to_partial(&path, |partial| {
                fs::write(partial, &image.bytes)
                    .with_context(|| format!("failed to write {}", path.display()))
            })
        },
        &mut print_progress,
    )?;
    print_warnings(&report.diagnostics);
    match plan.files {
        Files::One => println!(
            "render complete output={} frame={}",
            output.display(),
            last_frame
        ),
        Files::Sequence(_) => println!(
            "render complete output={} frames={}",
            output.display(),
            report.frames
        ),
    }
    println!("{}", render_summary(&report));
    print_node_timing(&report);
    Ok(())
}

fn print_progress(progress: RenderProgress) {
    if progress.frame == 1
        || progress.frame == progress.total_frames
        || (progress.frame - 1).is_multiple_of(60)
    {
        println!(
            "progress frame={}/{}",
            progress.frame, progress.total_frames
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_video(
    composition: &Composition,
    media_store: LocalMediaStore,
    output: &Path,
    choice: VideoEncoderChoice,
    render_output: &RenderOutput,
    cancel: CancelToken,
    max_text_glyphs: u32,
    profile_nodes: bool,
) -> Result<()> {
    let mut render = VideoRender::open(
        composition,
        media_store,
        choice,
        output,
        render_output,
        cancel,
    )?;
    render.set_max_text_glyphs(max_text_glyphs as usize);
    render.set_profile_nodes(profile_nodes);
    println!(
        "video_encoder name={} path={}",
        render.encoder(),
        render.path()
    );
    let report = render.run(&mut print_progress)?;
    print_warnings(&report.diagnostics);
    println!("{}", render_summary(&report));
    print_node_timing(&report);
    Ok(())
}

/// How many nodes the breakdown by node lists.
const NODES_PRINTED: usize = 10;

/// The slowest nodes' own bind time per frame, then what all nodes took against the whole bind,
/// when the render profiled nodes.
fn print_node_timing(report: &RenderReport) {
    if report.node_timing.is_empty() {
        return;
    }
    let per_frame =
        |duration: Duration| duration.as_secs_f64() * 1000.0 / f64::from(report.frames.max(1));
    let shown = &report.node_timing[..report.node_timing.len().min(NODES_PRINTED)];
    let width = |text: fn(&NodeTiming) -> usize| shown.iter().map(text).max().unwrap_or(0);
    let (id_width, kind_width, template_width) = (
        width(|node| node.node.to_string().len()),
        width(|node| node.kind.len()),
        width(|node| node.template.as_deref().map_or(0, str::len)),
    );
    let graph = &report.frame_graph;
    let stats = &graph.recorder;
    println!(
        "gpu resources peak_frame_bytes={} peak_unshared_bytes={} retained_bytes={} textures_created={} programs_created={} bind_group_hits={} bind_group_misses={} external_copies={}",
        stats.peak_frame_bytes,
        stats.peak_unshared_bytes,
        graph.retained_bytes,
        stats.textures_created,
        stats.programs_created,
        stats.bind_group_hits,
        stats.bind_group_misses,
        stats.external_copies,
    );
    println!("bind by node (ms per frame, top {NODES_PRINTED})");
    for node in shown {
        let template = node.template.as_deref().unwrap_or("");
        let template = if template_width == 0 {
            String::new()
        } else {
            format!("  {template:<template_width$}")
        };
        println!(
            "  {:>id_width$}  {:<kind_width$}{template}  {:.2}",
            node.node.to_string(),
            node.kind,
            per_frame(node.bind),
        );
    }
    let nodes: Duration = report.node_timing.iter().map(|node| node.bind).sum();
    println!(
        "  all nodes {:.2} of bind_ms {:.2}",
        per_frame(nodes),
        per_frame(report.timing.bind),
    );
}

/// The summary line, with passes per frame: those skipped because their output was kept from an
/// earlier frame, and those recorded.
fn render_summary(report: &RenderReport) -> String {
    let millis = |duration: Duration| duration.as_millis();
    let timing = &report.timing;
    let frames = f64::from(report.frames.max(1));
    format!(
        "render complete frames={} audio_mix_ms={} bind_ms={} upload_ms={} render_ms={} flush_ms={} gpu_ms={} readback_ms={} encode_send_ms={} encode_finish_ms={} total_ms={} held_bytes={} skipped_passes={:.1} submitted_passes={:.1}",
        report.frames,
        millis(timing.audio_mix),
        millis(timing.bind),
        millis(timing.upload),
        millis(timing.render),
        millis(timing.flush),
        millis(timing.gpu),
        millis(timing.readback),
        millis(timing.encode_send),
        millis(timing.encode_finish),
        millis(timing.total),
        report.held_bytes,
        report.skipped_passes as f64 / frames,
        report.submitted_passes as f64 / frames,
    )
}

#[cfg(test)]
mod tests {
    use super::failure_line;

    #[test]
    fn a_failed_run_prints_the_engine_code_of_the_failure() {
        use lumen_engine::{
            error::{LumenError, MediaFailure},
            media::AssetKind,
        };

        let media: LumenError = MediaFailure::not_found("logo.png", "no such file")
            .wanting(&[AssetKind::Image])
            .into();
        let error = anyhow::Error::new(media).context("failed to render");
        assert_eq!(
            failure_line(&error),
            "lumen failed (media.not_found): failed to render: image `logo.png` not found: no such file"
        );
        assert_eq!(
            failure_line(&anyhow::anyhow!("disk full")),
            "lumen failed: disk full"
        );

        let document = serde_json::json!({
            "timeline": { "duration_frames": 1 },
            "render_settings": { "width": 1, "height": 1 },
            "nodes": [
                { "id": 1, "type": "background", "params": { "typo": true } },
                { "id": 2, "type": "media_output" }
            ],
            "connections": [{ "from_node": 1, "to_node": 2, "to_port": "source" }]
        });
        let parse = lumen_engine::json::parse(&document.to_string()).unwrap_err();
        let message = parse.diagnostics()[0].message.clone();
        let error = anyhow::Error::new(parse).context("failed to parse composition c.json");
        assert_eq!(
            failure_line(&error),
            format!(
                "error node.unknown_param at /nodes/0/params/typo: {message}\n\
                 lumen failed: failed to parse composition c.json"
            )
        );
    }
}
