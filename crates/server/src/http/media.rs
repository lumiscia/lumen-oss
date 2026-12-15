use axum::{
    Json,
    body::Body,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use lumen_server_api::{
    CompleteMultipartRequest, CreateMediaBatchRequest, CreateMediaBatchResponse,
    CreateMediaRequest, ErrorCode, MAX_MEDIA_BATCH, Media, MediaKind, MediaResponse,
    MultipartUploadResponse, PartResponse, UploadTargetResponse, UrlMediaRequest,
};

use crate::assets::{NewUpload, StoreError};

use super::{errors::ApiError, routes::file_body, state::AppState};

const MAX_FILE_NAME_CHARS: usize = 255;
const MAX_CONTENT_TYPE_CHARS: usize = 255;

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::NotFound => Self::new(
                StatusCode::NOT_FOUND,
                ErrorCode::MediaNotFound,
                "media was not found",
            ),
            StoreError::NotPending => Self::new(
                StatusCode::CONFLICT,
                ErrorCode::MediaAlreadyUploaded,
                "media already has its content",
            ),
            StoreError::Busy => Self::new(
                StatusCode::CONFLICT,
                ErrorCode::MediaUploadInProgress,
                "media content is already being checked",
            ),
            StoreError::PartBusy(number) => Self::new(
                StatusCode::CONFLICT,
                ErrorCode::UploadPartInProgress,
                format!("part {number} is already being received; send it again once that ends"),
            ),
            StoreError::TooLarge(limit) => Self::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                ErrorCode::MediaTooLarge,
                format!("media exceeds the {limit} byte limit"),
            ),
            // The whole server's limit, not this client's rate, which frees as other uploads end.
            StoreError::TooManyPending(limit) => Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                ErrorCode::MediaUploadLimit,
                format!(
                    "{limit} uploads are already waiting for their content; send, delete or let one expire first"
                ),
            ),
            StoreError::ExceedsSize(size) => Self::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                ErrorCode::MediaTooLarge,
                format!("the bytes sent would hold more than sizeBytes, {size}"),
            ),
            StoreError::SizeMismatch { expected, received } => Self::new(
                StatusCode::BAD_REQUEST,
                ErrorCode::MediaSizeMismatch,
                format!("received {received} bytes, but sizeBytes is {expected}"),
            ),
            StoreError::UploadNotFound => Self::new(
                StatusCode::NOT_FOUND,
                ErrorCode::UploadNotFound,
                "multipart upload was not found",
            ),
            StoreError::InvalidParts(message) => Self::new(
                StatusCode::BAD_REQUEST,
                ErrorCode::InvalidUploadParts,
                message,
            ),
            StoreError::NotValidated => Self::new(
                StatusCode::CONFLICT,
                ErrorCode::MediaNotValidated,
                "media has no validated content",
            ),
            StoreError::Body(message) => Self::new(
                StatusCode::BAD_REQUEST,
                ErrorCode::InvalidRequestBody,
                format!("failed reading the request body: {message}"),
            ),
            StoreError::Io(error) => {
                tracing::warn!(%error, "media store write failed");
                Self::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    ErrorCode::MediaStoreFailed,
                    "failed to store media",
                )
            }
        }
    }
}

fn bounded(field: &str, value: String, max_chars: usize) -> Result<String, ApiError> {
    if value.is_empty() || value.chars().count() > max_chars {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequestBody,
            format!("{field} must be 1 to {max_chars} characters"),
        ));
    }
    Ok(value)
}

/// `input`'s fields, checked, naming them after `path` in an error.
fn new_upload(path: &str, input: CreateMediaRequest) -> Result<NewUpload, ApiError> {
    Ok(NewUpload {
        content_type: bounded(
            &format!("{path}contentType"),
            input.content_type,
            MAX_CONTENT_TYPE_CHARS,
        )?,
        file_name: bounded(
            &format!("{path}fileName"),
            input.file_name,
            MAX_FILE_NAME_CHARS,
        )?,
        size_bytes: input.size_bytes,
    })
}

fn upload_target(media: Media) -> UploadTargetResponse {
    let upload_url = format!("/media/{}/content", media.id);
    UploadTargetResponse { media, upload_url }
}

pub(super) async fn create_media(
    State(state): State<AppState>,
    input: Result<Json<CreateMediaRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(input) = input?;
    let media = state.assets.create(new_upload("", input)?)?;
    Ok((StatusCode::CREATED, Json(upload_target(media))).into_response())
}

/// Creates every listed media or none, checking each before any is created.
pub(super) async fn create_media_batch(
    State(state): State<AppState>,
    input: Result<Json<CreateMediaBatchRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(input) = input?;
    if input.media.is_empty() || input.media.len() > MAX_MEDIA_BATCH {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequestBody,
            format!("media must list 1 to {MAX_MEDIA_BATCH} items"),
        ));
    }
    let uploads = input
        .media
        .into_iter()
        .enumerate()
        .map(|(index, item)| new_upload(&format!("media[{index}]."), item))
        .collect::<Result<Vec<_>, _>>()?;
    let media = state.assets.create_batch(uploads)?;
    let media = media.into_iter().map(upload_target).collect();
    Ok((
        StatusCode::CREATED,
        Json(CreateMediaBatchResponse { media }),
    )
        .into_response())
}

pub(super) async fn put_content(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Body,
) -> Result<Json<MediaResponse>, ApiError> {
    let media = state
        .assets
        .put_content(&id, body.into_data_stream())
        .await?;
    Ok(Json(MediaResponse { media }))
}

pub(super) async fn start_multipart(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let upload_id = state.assets.start_multipart(&id)?;
    Ok((
        StatusCode::CREATED,
        Json(MultipartUploadResponse { upload_id }),
    )
        .into_response())
}

pub(super) async fn put_part(
    State(state): State<AppState>,
    Path((id, upload_id, part_number)): Path<(String, String, u32)>,
    body: Body,
) -> Result<Json<PartResponse>, ApiError> {
    let etag = state
        .assets
        .put_part(&id, &upload_id, part_number, body.into_data_stream())
        .await?;
    Ok(Json(PartResponse { etag, part_number }))
}

pub(super) async fn complete_multipart(
    State(state): State<AppState>,
    Path((id, upload_id)): Path<(String, String)>,
    input: Result<Json<CompleteMultipartRequest>, JsonRejection>,
) -> Result<Json<MediaResponse>, ApiError> {
    let Json(input) = input?;
    let parts: Vec<(u32, String)> = input
        .parts
        .into_iter()
        .map(|part| (part.part_number, part.etag))
        .collect();
    let media = state
        .assets
        .complete_multipart(&id, &upload_id, &parts)
        .await?;
    Ok(Json(MediaResponse { media }))
}

/// Downloads `url` once, through the same address checks as manifest media, and keeps the file.
pub(super) async fn create_url_media(
    State(state): State<AppState>,
    input: Result<Json<UrlMediaRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(input) = input?;
    let file_name = match input.file_name {
        Some(name) => bounded("fileName", name, MAX_FILE_NAME_CHARS)?,
        None => file_name_of(&input.url),
    };
    // Removed when this request ends, including when its client goes away, unless imported.
    let target = state.assets.import_dir().map_err(StoreError::from)?;
    let downloaded = state
        .media_client
        .download(
            &file_name,
            &input.url,
            &target.file,
            state.assets.max_bytes(),
            None,
        )
        .await;
    let downloaded = match downloaded {
        Ok(downloaded) => downloaded,
        Err(failure) => {
            let error = failure.error;
            let status = match error.code {
                ErrorCode::MediaDownloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
                // A host this server won't fetch from isn't a transient failure.
                _ if failure.non_public_host => StatusCode::UNPROCESSABLE_ENTITY,
                _ if error.retryable => StatusCode::BAD_GATEWAY,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            return Err(ApiError::rejected(status, error));
        }
    };
    let upload = NewUpload {
        content_type: downloaded
            .content_type
            .filter(|value| !value.is_empty() && value.len() <= MAX_CONTENT_TYPE_CHARS)
            .unwrap_or_else(|| "application/octet-stream".to_string()),
        file_name,
        size_bytes: downloaded.bytes,
    };
    let media = state.assets.import(target, input.url, upload).await?;
    Ok((StatusCode::CREATED, Json(MediaResponse { media })).into_response())
}

/// The last path segment of `url`, or `download`.
fn file_name_of(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|url| {
            url.path_segments()?
                .next_back()
                .filter(|segment| !segment.is_empty())
                .map(str::to_string)
        })
        .filter(|name| name.chars().count() <= MAX_FILE_NAME_CHARS)
        .unwrap_or_else(|| "download".to_string())
}

pub(super) async fn get_media(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<MediaResponse>, ApiError> {
    Ok(Json(MediaResponse {
        media: state.assets.get(&id)?,
    }))
}

pub(super) async fn delete_media(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state.assets.delete(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The validated bytes, served as the declared type only when it agrees with what they are.
pub(super) async fn get_content(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let (path, media) = state.assets.content(&id)?;
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| StoreError::NotFound)?;
    let length = file.metadata().await.map_err(StoreError::from)?.len();
    let content_type = media
        .kind
        .filter(|kind| declares_kind(&media.content_type, *kind))
        .and_then(|_| HeaderValue::from_str(&media.content_type).ok())
        .unwrap_or_else(|| HeaderValue::from_static("application/octet-stream"));
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, content_type);
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok((StatusCode::OK, headers, file_body(file, 64 * 1024)).into_response())
}

fn declares_kind(content_type: &str, kind: MediaKind) -> bool {
    let content_type = content_type.to_ascii_lowercase();
    let prefixes: &[&str] = match kind {
        MediaKind::Image => &["image/"],
        MediaKind::Video => &["video/"],
        MediaKind::Audio => &["audio/"],
        MediaKind::Font => &["font/", "application/font-", "application/x-font-"],
        MediaKind::Model => &["model/gltf-binary"],
        MediaKind::Environment => &[
            "image/vnd.radiance",
            "image/x-hdr",
            "image/x-exr",
            "image/aces",
        ],
    };
    prefixes
        .iter()
        .any(|prefix| content_type.starts_with(prefix))
        && !content_type.contains("svg")
}
