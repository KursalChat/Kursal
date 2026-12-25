use crate::{
    api::cmd_wrapper,
    apiserver::{APIAppState, Result, types::APIError},
    dto::{ContactResponse, LtcFollowRotations, LtcLimits, LtcStatusDto, OtpResponse},
};
use axum::{Json, body::Bytes, extract::State, http::StatusCode};

#[utoipa::path(
    post,
    path = "/otp/generate",
    tag = "OTP",
    responses(
        (status = 200, description = "Generated OTP", body = OtpResponse),
        (status = 500, description = "Internal server error", body = APIError),
        (status = 503, description = "Not connected to the network", body = APIError)
    )
)]
pub(crate) async fn api_otp_generate(
    State(state): State<APIAppState>,
) -> Result<Json<OtpResponse>> {
    let otp = cmd_wrapper::generate_otp().await?;
    cmd_wrapper::publish_otp(state, otp.otp.clone()).await?;

    Ok(Json(otp))
}

#[utoipa::path(
    post,
    path = "/otp/fetch",
    tag = "OTP",
    request_body = OtpResponse,
    responses(
        (status = 200, description = "Fetched OTP", body = ContactResponse),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_otp_fetch(
    State(state): State<APIAppState>,
    Json(OtpResponse { otp }): Json<OtpResponse>,
) -> Result<Json<ContactResponse>> {
    cmd_wrapper::fetch_otp(state, otp)
        .await
        .map(Json)
        .map_err(Into::into)
}

#[utoipa::path(
    get,
    path = "/ltc",
    tag = "LTC",
    responses(
        (status = 200, description = "Got LTC status", body = LtcStatusDto),
        (status = 404, description = "No LTC exists", body = APIError),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_ltc_status(State(state): State<APIAppState>) -> Result<Json<LtcStatusDto>> {
    cmd_wrapper::get_ltc_status(state)
        .await?
        .map(Json)
        .ok_or_else(|| APIError::new(StatusCode::NOT_FOUND, "No LTC"))
}

#[utoipa::path(
    post,
    path = "/ltc",
    tag = "LTC",
    request_body = LtcLimits,
    responses(
        (status = 200, description = "Created LTC", body = LtcStatusDto),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_ltc_create(
    State(state): State<APIAppState>,
    Json(LtcLimits { max_uses, ttl_secs }): Json<LtcLimits>,
) -> Result<Json<LtcStatusDto>> {
    cmd_wrapper::create_ltc(state, max_uses, ttl_secs)
        .await
        .map(Json)
        .map_err(Into::into)
}

#[utoipa::path(
    delete,
    path = "/ltc",
    tag = "LTC",
    responses(
        (status = 200, description = "Revoked LTC"),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_ltc_revoke(State(state): State<APIAppState>) -> Result<()> {
    cmd_wrapper::revoke_ltc(state).await.map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/ltc/export",
    tag = "LTC",
    responses(
        (status = 200, description = "Exported LTC", body = Vec<u8>, content_type = "application/octet-stream"),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_ltc_export(State(state): State<APIAppState>) -> Result<Vec<u8>> {
    cmd_wrapper::export_ltc(state).await.map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/ltc/import",
    tag = "LTC",
    request_body(
        content = Vec<u8>,
        content_type = "application/octet-stream"
    ),
    responses(
        (status = 200, description = "Imported LTC", body = ContactResponse),
        (status = 400, description = "Invalid LTC payload", body = APIError),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_ltc_import(
    State(state): State<APIAppState>,
    bytes: Bytes,
) -> Result<Json<ContactResponse>> {
    cmd_wrapper::import_ltc(state, bytes.to_vec())
        .await
        .map(Json)
        .map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/ltc/limits",
    tag = "LTC",
    request_body = LtcLimits,
    responses(
        (status = 200, description = "LTC limits set", body = LtcStatusDto),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_ltc_limits(
    State(state): State<APIAppState>,
    Json(LtcLimits { max_uses, ttl_secs }): Json<LtcLimits>,
) -> Result<Json<LtcStatusDto>> {
    cmd_wrapper::update_ltc_limits(state, max_uses, ttl_secs)
        .await
        .map(Json)
        .map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/ltc/follow_rotations",
    tag = "LTC",
    request_body = LtcFollowRotations,
    responses(
        (status = 200, description = "Changed LTC following rotations setting", body = LtcStatusDto),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_ltc_follow_rotations(
    State(state): State<APIAppState>,
    Json(LtcFollowRotations { enabled }): Json<LtcFollowRotations>,
) -> Result<Json<LtcStatusDto>> {
    cmd_wrapper::set_ltc_follow_rotations(state, enabled)
        .await
        .map(Json)
        .map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/ltc/republish",
    tag = "LTC",
    responses(
        (status = 200, description = "Republished LTC", body = LtcStatusDto),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_ltc_republish_pointer(
    State(state): State<APIAppState>,
) -> Result<Json<LtcStatusDto>> {
    cmd_wrapper::republish_ltc_pointer(state)
        .await
        .map(Json)
        .map_err(Into::into)
}
