use crate::{
    api::cmd_wrapper,
    apiserver::{APIAppState, Result, types::APIError},
    dto::NetworkStatusDto,
};
use axum::{Json, extract::State};

#[utoipa::path(
    get,
    path = "/network",
    tag = "Network",
    responses(
        (status = 200, description = "Network status", body = NetworkStatusDto),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_network_status(
    State(state): State<APIAppState>,
) -> Result<Json<NetworkStatusDto>> {
    cmd_wrapper::network_status(state)
        .await
        .map(Json)
        .map_err(Into::into)
}
