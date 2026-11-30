use axum::{
    Extension, Json,
    body::Body,
    extract::{Multipart, Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use serde::Serialize;
use tokio::fs;
use utoipa::ToSchema;

use super::transactions::Transaction;
use crate::{
    auth::AuthUser,
    db::{generate_tsid, run_db},
    error::ApiError,
    schema::{attachments, transactions},
    state::AppState,
    tsid::Tsid,
};

const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;
const ALLOWED_CONTENT_TYPES: &[&str] = &[
    "application/pdf",
    "image/jpeg",
    "image/png",
    "image/gif",
    "image/webp",
];

#[derive(Queryable, Selectable, Identifiable, Associations, Serialize, ToSchema)]
#[diesel(table_name = attachments)]
#[diesel(belongs_to(Transaction))]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub(crate) struct Attachment {
    #[schema(value_type = String, example = "1234567890123")]
    id: Tsid,
    #[serde(skip_serializing)]
    #[allow(dead_code)]
    user_id: Tsid,
    #[schema(value_type = String, example = "1234567890123")]
    transaction_id: Tsid,
    original_filename: String,
    content_type: String,
    storage_name: String,
    size_bytes: i64,
    created_at: DateTime<Utc>,
}

#[derive(ToSchema)]
#[allow(dead_code)]
pub(crate) struct UploadAttachmentRequest {
    #[schema(value_type = String, format = Binary)]
    file: String,
}

#[derive(Insertable)]
#[diesel(table_name = attachments)]
struct NewAttachment {
    user_id: Tsid,
    id: Tsid,
    transaction_id: Tsid,
    original_filename: String,
    content_type: String,
    storage_name: String,
    size_bytes: i64,
}

fn valid_file_signature(content_type: &str, bytes: &[u8]) -> bool {
    match content_type {
        "application/pdf" => bytes.starts_with(b"%PDF-"),
        "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "image/webp" => bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP",
        _ => false,
    }
}

fn file_extension(content_type: &str) -> &'static str {
    match content_type {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "bin",
    }
}

#[utoipa::path(
    get,
    path = "/transactions/{transaction_id}/attachments",
    params(("transaction_id" = String, Path, description = "Transaction TSID")),
    responses(
        (status = 200, description = "Attachments for the transaction", body = [Attachment]),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Transaction not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Attachments"
)]
pub(crate) async fn list_attachments(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(transaction_id): Path<Tsid>,
) -> Result<Json<Vec<Attachment>>, ApiError> {
    let rows = run_db(state.pool, move |connection| {
        if !transactions::table
            .find(transaction_id)
            .filter(transactions::user_id.eq(user.user_id))
            .select(transactions::id)
            .first::<Tsid>(connection)
            .optional()
            .map_err(ApiError::from_database)?
            .is_some()
        {
            return Err(ApiError::not_found("transaction not found"));
        }
        attachments::table
            .filter(attachments::transaction_id.eq(transaction_id))
            .filter(attachments::user_id.eq(user.user_id))
            .order(attachments::created_at.asc())
            .select(Attachment::as_select())
            .load(connection)
            .map_err(ApiError::from_database)
    })
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/transactions/{transaction_id}/attachments",
    params(("transaction_id" = String, Path, description = "Transaction TSID")),
    request_body(content = UploadAttachmentRequest, content_type = "multipart/form-data"),
    responses(
        (status = 201, description = "Attachment uploaded", body = Attachment),
        (status = 400, description = "Invalid or unsupported file"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Transaction not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Attachments"
)]
pub(crate) async fn upload_attachment(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(transaction_id): Path<Tsid>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<Attachment>), ApiError> {
    let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| ApiError::bad_request("invalid multipart upload"))?
    else {
        return Err(ApiError::bad_request("a file field is required"));
    };
    if field.name() != Some("file") {
        return Err(ApiError::bad_request(
            "multipart file field must be named 'file'",
        ));
    }
    let original_filename = field
        .file_name()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("attachment")
        .to_owned();
    let content_type = field
        .content_type()
        .ok_or_else(|| ApiError::bad_request("file content type is required"))?
        .to_owned();
    if !ALLOWED_CONTENT_TYPES.contains(&content_type.as_str()) {
        return Err(ApiError::bad_request(
            "only PDF, JPEG, PNG, GIF, and WebP files are allowed",
        ));
    }
    let bytes = field
        .bytes()
        .await
        .map_err(|_| ApiError::bad_request("could not read uploaded file"))?;
    if bytes.is_empty() || bytes.len() > MAX_UPLOAD_BYTES {
        return Err(ApiError::bad_request(
            "file must be non-empty and no larger than 10 MiB",
        ));
    }
    if !valid_file_signature(&content_type, &bytes) {
        return Err(ApiError::bad_request(
            "file contents do not match the declared content type",
        ));
    }

    let transaction_exists = run_db(state.pool.clone(), move |connection| {
        transactions::table
            .find(transaction_id)
            .filter(transactions::user_id.eq(user.user_id))
            .select(transactions::id)
            .first::<Tsid>(connection)
            .optional()
            .map(|transaction| transaction.is_some())
            .map_err(ApiError::from_database)
    })
    .await?;
    if !transaction_exists {
        return Err(ApiError::not_found("transaction not found"));
    }

    let attachment_id = run_db(state.pool.clone(), generate_tsid).await?;
    let storage_name = format!("{}.{}", attachment_id, file_extension(&content_type));
    let file_path = state.attachment_dir.join(&storage_name);
    fs::write(&file_path, &bytes).await.map_err(|error| {
        tracing::error!(?error, "could not store uploaded attachment");
        ApiError::internal()
    })?;

    let new_attachment = NewAttachment {
        user_id: user.user_id,
        id: attachment_id,
        transaction_id,
        original_filename,
        content_type,
        storage_name,
        size_bytes: bytes.len() as i64,
    };
    let inserted = run_db(state.pool, move |connection| {
        diesel::insert_into(attachments::table)
            .values(&new_attachment)
            .returning(Attachment::as_returning())
            .get_result(connection)
            .map_err(ApiError::from_database)
    })
    .await;

    match inserted {
        Ok(attachment) => Ok((StatusCode::CREATED, Json(attachment))),
        Err(error) => {
            if let Err(cleanup_error) = fs::remove_file(&file_path).await {
                tracing::error!(
                    ?cleanup_error,
                    "could not clean up failed attachment upload"
                );
            }
            Err(error)
        }
    }
}

#[utoipa::path(
    get,
    path = "/transactions/{transaction_id}/attachments/{attachment_id}",
    params(
        ("transaction_id" = String, Path, description = "Transaction TSID"),
        ("attachment_id" = String, Path, description = "Attachment TSID")
    ),
    responses(
        (status = 200, description = "Attachment file bytes", content_type = "application/octet-stream", body = String),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Attachment not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Attachments"
)]
pub(crate) async fn download_attachment(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path((transaction_id, attachment_id)): Path<(Tsid, Tsid)>,
) -> Result<Response, ApiError> {
    let attachment = run_db(state.pool, move |connection| {
        attachments::table
            .filter(attachments::transaction_id.eq(transaction_id))
            .filter(attachments::user_id.eq(user.user_id))
            .find(attachment_id)
            .select(Attachment::as_select())
            .first(connection)
            .map_err(ApiError::from_database)
    })
    .await?;
    let bytes = fs::read(state.attachment_dir.join(&attachment.storage_name))
        .await
        .map_err(|error| {
            tracing::error!(?error, attachment_id = %attachment.id, "could not read attachment");
            ApiError::internal()
        })?;
    let content_type =
        HeaderValue::from_str(&attachment.content_type).map_err(|_| ApiError::internal())?;
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, content_type);
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"attachment\""),
    );
    Ok((headers, Body::from(bytes)).into_response())
}

#[utoipa::path(
    delete,
    path = "/transactions/{transaction_id}/attachments/{attachment_id}",
    params(
        ("transaction_id" = String, Path, description = "Transaction TSID"),
        ("attachment_id" = String, Path, description = "Attachment TSID")
    ),
    responses(
        (status = 204, description = "Attachment deleted"),
        (status = 401, description = "Authentication required"),
        (status = 404, description = "Attachment not found")
    ),
    security(("BearerAuth" = [])),
    tag = "Attachments"
)]
pub(crate) async fn delete_attachment(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path((transaction_id, attachment_id)): Path<(Tsid, Tsid)>,
) -> Result<StatusCode, ApiError> {
    let storage_name = run_db(state.pool, move |connection| {
        let attachment = attachments::table
            .filter(attachments::transaction_id.eq(transaction_id))
            .filter(attachments::user_id.eq(user.user_id))
            .find(attachment_id)
            .select(Attachment::as_select())
            .first::<Attachment>(connection)
            .map_err(ApiError::from_database)?;
        diesel::delete(attachments::table.find(attachment_id))
            .execute(connection)
            .map_err(ApiError::from_database)?;
        Ok(attachment.storage_name)
    })
    .await?;
    fs::remove_file(state.attachment_dir.join(storage_name))
        .await
        .map_err(|error| {
            tracing::error!(?error, "could not remove attachment file");
            ApiError::internal()
        })?;
    Ok(StatusCode::NO_CONTENT)
}
