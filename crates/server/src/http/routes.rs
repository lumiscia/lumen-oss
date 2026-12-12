use std::sync::Arc;

use axum::{
    Json,
    body::{Body, Bytes},
    extract::{FromRequestParts, Path, State, rejection::JsonRejection, ws::WebSocketUpgrade},
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use lumen_engine::render::{self, RenderConfig, RenderPlan, check_composition};
use lumen_engine::{
    composition::Composition,
    media::{AssetResolver, BoundSources, MediaBindings},
};
use lumen_ffmpeg::{BitDepth, EncodeCodec, QualityRequest};
use lumen_server_api::{
    CheckReport, CheckRequest, CreateRenderResponse, ErrorCode, Health, RenderRequest,
    RenderResponse, VideoBitDepth, VideoCodec,
};
use tokio::{io::AsyncReadExt, sync::OwnedSemaphorePermit};

use crate::{
    Artifact, RenderJob, RenderJobError, RenderRecord, RenderStatus, asset_bindings,
    assets::JobAssets,
    current_timestamp, execute_render_job, input_hash, new_render_id, validate_media_manifest,
    wire::{check_report, render_output},
};

use super::{
    errors::ApiError,
    state::{AppState, RenderTicket},
    ws::render_socket_session,
};

pub(super) async fn health() -> Json<Health> {
    Json(Health {
        ok: true,
        service: "lumen-server".to_string(),
        version: lumen_engine::SCHEMA_VERSION.to_string(),
    })
}

fn encode_codec(codec: VideoCodec) -> EncodeCodec {
    match codec {
        VideoCodec::H264 => EncodeCodec::H264,
        VideoCodec::Hevc => EncodeCodec::Hevc,
        VideoCodec::Av1 => EncodeCodec::Av1,
        VideoCodec::Prores => EncodeCodec::ProRes,
        VideoCodec::Vp9 => EncodeCodec::Vp9,
    }
}

fn bit_depth(depth: VideoBitDepth) -> BitDepth {
    match depth {
        VideoBitDepth::Eight => BitDepth::Eight,
        VideoBitDepth::Ten => BitDepth::Ten,
    }
}

pub(super) async fn create_render(
    State(state): State<AppState>,
    input: Result<Json<RenderRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(input) = input?;
    // Held from here, so a refused request has taken nothing and an invalid one gives its place back.
    let ticket = state
        .reserve_render()
        .ok_or_else(|| ApiError::queue_full(state.max_queued_renders()))?;
    if input.webhook_url.is_some() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            ErrorCode::WebhooksUnsupported,
            "lumen-server does not deliver webhooks; remove webhookUrl and poll the render or use its socket",
        ));
    }
    validate_media_manifest(&input.media)
        .map_err(|error| ApiError::rejected(StatusCode::UNPROCESSABLE_ENTITY, error))?;
    let bindings = asset_bindings(&input.assets, &input.media)
        .map_err(|error| ApiError::rejected(StatusCode::UNPROCESSABLE_ENTITY, error))?;
    // Resolving leases each asset, so the sweep keeps it until the render ends. Only the assets
    // the composition uses resolve, whatever else `assets` binds.
    let assets = Arc::new(state.assets.job_assets());
    let config = state.render_config.clone();
    let (input, bindings, composition) = tokio::task::spawn_blocking({
        let assets = Arc::clone(&assets);
        move || {
            let composition = load_composition(&input, assets, &bindings, &config);
            (input, bindings, composition)
        }
    })
    .await
    .map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::CheckFailed,
            format!("check worker join failed: {error}"),
        )
    })?;
    let composition = composition?;

    // Planned now with the resolver the render uses, so a request it would fail is refused here.
    let request = render::RenderRequest {
        output: render_output(input.output.unwrap_or_default()),
        quality: QualityRequest {
            preset: input.quality,
            codec: input.codec.map(encode_codec),
            bit_depth: input.bit_depth.map(bit_depth),
            alpha: input.alpha,
            ..QualityRequest::default()
        },
        default_encoder: QualityRequest::default().with_env_encoder().encoder,
        scale: input.scale,
    };
    let RenderPlan {
        output,
        encoder,
        scale: render_scale,
        ..
    } = render::plan(
        &composition,
        &request,
        &state.quality,
        Some(&state.sequence_limits),
    )
    .map_err(|error| {
        ApiError::rejected(
            StatusCode::UNPROCESSABLE_ENTITY,
            RenderJobError::refused(&error),
        )
    })?;

    let id = new_render_id();
    let record = RenderRecord::new(
        id.clone(),
        current_timestamp(),
        input_hash(
            &input.composition,
            &input.media,
            &input.assets,
            encoder.as_ref(),
            &output,
            render_scale,
        ),
    );
    let render = record.render(&RenderStatus::Queued);

    // A waiting render's place is held by its record, so cancelling it can give the place back.
    let slot = match ticket {
        RenderTicket::Running(permit) => Some(permit),
        RenderTicket::Waiting(spot) => {
            record.hold_queue_spot(spot);
            None
        }
    };
    let (max_text_glyphs, sequence_limits) = (state.max_text_glyphs, state.sequence_limits);
    let destination = state.render_destination(&id, output.format);
    let job = RenderJob {
        id,
        composition,
        media: input.media,
        encoder,
        output,
        render_scale,
        sequence_limits,
        max_text_glyphs,
        assets,
        bindings,
        destination,
    };
    state
        .start_render(record, |record| {
            spawn_render_task(state.clone(), record, slot, job)
        })
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                ErrorCode::RenderCancelled,
                "server is shutting down",
            )
        })?;

    Ok((
        StatusCode::ACCEPTED,
        Json(CreateRenderResponse {
            cached: false,
            render,
        }),
    )
        .into_response())
}

/// The request's composition, with its timing expressions resolved from the uploaded media they
/// read.
fn load_composition(
    input: &RenderRequest,
    assets: Arc<JobAssets>,
    bindings: &MediaBindings,
    config: &RenderConfig,
) -> Result<Composition, ApiError> {
    let staged = |name: &str| input.media.contains_key(name);
    let value = render::resolve_uploaded_timing(
        &input.composition,
        &staged,
        Arc::clone(&assets) as Arc<dyn AssetResolver>,
        bindings,
        config,
    )
    .map_err(|error| ApiError::invalid_composition(&error))?;
    let composition = lumen_engine::json::parse_value(&value)
        .map_err(|error| ApiError::invalid_composition(&error))?;
    let asset_errors = lumen_engine::json::check_composition(
        &composition,
        &value,
        None,
        Some(&BoundSources {
            assets: assets.as_ref(),
            bindings,
        }),
    );
    if asset_errors.iter().any(|diagnostic| diagnostic.is_error()) {
        return Err(ApiError::invalid_diagnostics(&asset_errors));
    }
    Ok(composition)
}

/// A place among the checks that may wait or run at once. Extracted before the body, so a check
/// refused for it is never read or parsed.
pub(super) struct CheckAdmission(OwnedSemaphorePermit);

impl FromRequestParts<AppState> for CheckAdmission {
    type Rejection = ApiError;

    async fn from_request_parts(_: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        Arc::clone(&state.check_admissions)
            .try_acquire_owned()
            .map(Self)
            .map_err(|_| ApiError::checks_full(state.max_queued_renders()))
    }
}

/// What is wrong with a composition, without rendering it. Fonts resolve as a render's would,
/// counting the manifest's media, and bound names resolve in the media store.
pub(super) async fn check_render(
    State(state): State<AppState>,
    CheckAdmission(admission): CheckAdmission,
    input: Result<Json<CheckRequest>, JsonRejection>,
) -> Result<Json<CheckReport>, ApiError> {
    let Json(input) = input?;
    validate_media_manifest(&input.media)
        .map_err(|error| ApiError::rejected(StatusCode::UNPROCESSABLE_ENTITY, error))?;
    let bindings = asset_bindings(&input.assets, &input.media)
        .map_err(|error| ApiError::rejected(StatusCode::UNPROCESSABLE_ENTITY, error))?;
    // Held until the check ends, even when the client leaves first.
    let slot = Arc::clone(&state.check_slots)
        .acquire_owned()
        .await
        .expect("check slots are never closed");
    let (assets, config) = (state.assets, state.render_config);
    let report = tokio::task::spawn_blocking(move || {
        let _held = (admission, slot);
        let staged = |name: &str| input.media.contains_key(name);
        let assets: Arc<dyn AssetResolver> = Arc::new(assets);
        match render::resolve_uploaded_timing(
            &input.composition,
            &staged,
            Arc::clone(&assets),
            &bindings,
            &config,
        ) {
            Ok(composition) => {
                check_composition(&composition, &staged, assets.as_ref(), &bindings, &config)
            }
            Err(error) => render::CheckReport::new(error.into_diagnostics()),
        }
    })
    .await
    .map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::CheckFailed,
            format!("check worker join failed: {error}"),
        )
    })?;
    Ok(Json(check_report(report)))
}

/// The render as it is now, for both `GET /renders/{id}` and `GET /renders/{id}/progress`.
pub(super) async fn get_render(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RenderResponse>, ApiError> {
    let record = state.get(&id).ok_or_else(ApiError::not_found)?;
    let status = record.status.borrow().clone();
    Ok(Json(RenderResponse {
        render: record.render(&status),
    }))
}

/// Cancels a queued or running render. A queued render ends as `cancelled` before the response, so
/// it answers `200`; a running one answers `202` with its current status and ends at its next frame
/// boundary. A render that has already ended is returned as it is with `200`, so repeating the
/// request is harmless and a finished render keeps its result.
pub(super) async fn cancel_render(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<RenderResponse>), ApiError> {
    let record = state.get(&id).ok_or_else(ApiError::not_found)?;
    state.cancel(&record);
    let status = record.status.borrow().clone();
    let code = if status.is_terminal() {
        StatusCode::OK
    } else {
        StatusCode::ACCEPTED
    };
    Ok((
        code,
        Json(RenderResponse {
            render: record.render(&status),
        }),
    ))
}

pub(super) async fn render_socket(
    State(state): State<AppState>,
    Path(id): Path<String>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let record = state.get(&id).ok_or_else(ApiError::not_found)?;
    let status = record.status.subscribe();
    Ok(ws.on_upgrade(move |socket| render_socket_session(socket, status, id)))
}

pub(super) async fn get_render_artifact(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let record = state.get(&id).ok_or_else(ApiError::not_found)?;
    let status = record.status.borrow().clone();
    match status {
        RenderStatus::Succeeded { artifact } => {
            // An evicted render's file is gone, as its record is.
            let file = artifact.file.open().await.map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    ApiError::not_found()
                } else {
                    tracing::error!(render_id = %id, %error, "failed to open render artifact");
                    ApiError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        ErrorCode::OutputIo,
                        "failed to read the finished render",
                    )
                }
            })?;
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(artifact.content_type),
            );
            headers.insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&format!(
                    "attachment; filename=\"{id}.{}\"",
                    artifact.extension
                ))
                .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
            );
            headers.insert(header::CONTENT_LENGTH, artifact.file.size().into());
            Ok((StatusCode::OK, headers, file_body(file, 256 * 1024)).into_response())
        }
        RenderStatus::Failed { error, .. } | RenderStatus::Cancelled { error, .. } => {
            Err(ApiError::rejected(StatusCode::CONFLICT, error))
        }
        _ => Err(ApiError::new(
            StatusCode::CONFLICT,
            ErrorCode::ArtifactNotReady,
            "render has not finished",
        )),
    }
}

/// The contents of `file`, read `chunk_bytes` at a time as the client takes them.
pub(super) fn file_body(file: tokio::fs::File, chunk_bytes: usize) -> Body {
    Body::from_stream(futures_util::stream::try_unfold(
        file,
        move |mut file| async move {
            let mut chunk = vec![0; chunk_bytes];
            let read = file.read(&mut chunk).await?;
            chunk.truncate(read);
            Ok::<_, std::io::Error>((read > 0).then(|| (Bytes::from(chunk), file)))
        },
    ))
}

struct ReleaseQueueSpot(Arc<RenderRecord>);

impl Drop for ReleaseQueueSpot {
    fn drop(&mut self) {
        self.0.release_queue_spot();
    }
}

fn spawn_render_task(
    state: AppState,
    record: Arc<RenderRecord>,
    slot: Option<OwnedSemaphorePermit>,
    job: RenderJob,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // A queued task that ends any other way still gives its queue place back.
        let _queue_place = ReleaseQueueSpot(Arc::clone(&record));
        let _render_slot = match slot {
            Some(permit) => permit,
            None => {
                let permit = tokio::select! {
                    permit = Arc::clone(&state.render_slots).acquire_owned() => {
                        permit.expect("render slots are never closed")
                    }
                    () = record.cancellation.cancelled() => return,
                };
                record.release_queue_spot();
                permit
            }
        };
        // A render cancelled while queued has already ended.
        let started = record.status.send_if_modified(|status| {
            let queued = matches!(status, RenderStatus::Queued);
            if queued {
                *status = RenderStatus::Staging;
            }
            queued
        });
        if !started {
            return;
        }

        let progress_record = Arc::clone(&record);
        let min_delta = state.progress_min_delta;
        let mut woken_at = 0.0;
        let result = execute_render_job(
            job,
            &state.media_client,
            &state.render_config,
            &record.cancellation,
            move |event| {
                progress_record.set_frame(
                    event.frame,
                    event.total_frames,
                    min_delta,
                    &mut woken_at,
                );
            },
        )
        .await;

        match result {
            Ok(completed) => state.finish(
                &record,
                RenderStatus::Succeeded {
                    artifact: Artifact {
                        url: format!("/renders/{}/artifact", record.id),
                        file: Arc::new(completed.file),
                        content_type: completed.format.content_type(),
                        extension: completed.format.extension(),
                        render_ms: completed.render_ms,
                    },
                },
            ),
            Err(error) => state.fail(&record, error),
        }
    })
}
