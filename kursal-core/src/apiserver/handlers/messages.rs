use crate::{
    api::cmd_wrapper,
    apiserver::{APIAppState, Result, types::APIError},
    dto::MessageResponse,
};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
pub(crate) struct APIMessageSend {
    text: String,
    reply_to: Option<String>,
}

#[utoipa::path(
    post,
    path = "/messages/{contact_id}",
    tag = "Messages",
    request_body = APIMessageSend,
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
    ),
    responses(
        (status = 200, description = "Sent message", body = String),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_messages_send(
    State(state): State<APIAppState>,
    Path(contact_id): Path<String>,
    Json(APIMessageSend { text, reply_to }): Json<APIMessageSend>,
) -> Result<String> {
    cmd_wrapper::send_text(state, contact_id, text, reply_to)
        .await
        .map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/typing/{contact_id}",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID")
    ),
    responses(
        (status = 200, description = "Typing indicator sent")
    )
)]
pub(crate) async fn api_typing(
    State(state): State<APIAppState>,
    Path(contact_id): Path<String>,
) -> Result<()> {
    cmd_wrapper::send_typing_indicator(state, contact_id)
        .await
        .map_err(Into::into)
}

#[utoipa::path(
    delete,
    path = "/messages/{contact_id}/{message_id}/local",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
        ("message_id" = String, Path, description = "Message ID"),
    ),
    responses(
        (status = 200, description = "Deleted message locally")
    )
)]
pub(crate) async fn api_message_delete_local(
    State(state): State<APIAppState>,
    Path((contact_id, message_id)): Path<(String, String)>,
) -> Result<()> {
    cmd_wrapper::delete_local_message(state, contact_id, message_id)
        .await
        .map_err(Into::into)
}

#[utoipa::path(
    delete,
    path = "/messages/{contact_id}/{message_id}",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
        ("message_id" = String, Path, description = "Message ID"),
    ),
    responses(
        (status = 200, description = "Deleted message")
    )
)]
pub(crate) async fn api_message_delete(
    State(state): State<APIAppState>,
    Path((contact_id, message_id)): Path<(String, String)>,
) -> Result<()> {
    cmd_wrapper::delete_message_for_everyone(state, contact_id, message_id)
        .await
        .map(|_| ())
        .map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/messages/{contact_id}/{message_id}/pin",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
        ("message_id" = String, Path, description = "Message ID"),
    ),
    responses(
        (status = 200, description = "Pinned message")
    )
)]
pub(crate) async fn api_message_pin(
    State(state): State<APIAppState>,
    Path((contact_id, message_id)): Path<(String, String)>,
) -> Result<()> {
    cmd_wrapper::pin_message(state, contact_id, message_id, true)
        .await
        .map(|_| ())
        .map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/messages/{contact_id}/{message_id}/unpin",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
        ("message_id" = String, Path, description = "Message ID"),
    ),
    responses(
        (status = 200, description = "Unpinned message")
    )
)]
pub(crate) async fn api_message_unpin(
    State(state): State<APIAppState>,
    Path((contact_id, message_id)): Path<(String, String)>,
) -> Result<()> {
    cmd_wrapper::pin_message(state, contact_id, message_id, false)
        .await
        .map(|_| ())
        .map_err(Into::into)
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct APIMessageEdit {
    text: String,
}

#[utoipa::path(
    patch,
    path = "/messages/{contact_id}/{message_id}",
    tag = "Messages",
    request_body = APIMessageEdit,
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
        ("message_id" = String, Path, description = "Message ID"),
    ),
    responses(
        (status = 200, description = "Edited message")
    )
)]
pub(crate) async fn api_message_edit(
    State(state): State<APIAppState>,
    Path((contact_id, message_id)): Path<(String, String)>,
    Json(APIMessageEdit { text }): Json<APIMessageEdit>,
) -> Result<()> {
    cmd_wrapper::edit_message(state, contact_id, message_id, text)
        .await
        .map(|_| ())
        .map_err(Into::into)
}

#[derive(Deserialize)]
pub(crate) struct APIMessagesGet {
    limit: usize,
    before: Option<String>,
}

#[utoipa::path(
    get,
    path = "/messages/{contact_id}",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
        ("limit" = usize, Query, description = "Message count"),
        ("before" = Option<String>, Query, description = "Before a certain message"),
    ),
    responses(
        (status = 200, description = "Got messages", body = Vec<MessageResponse>),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_messages_get(
    State(state): State<APIAppState>,
    Path(contact_id): Path<String>,
    query: Query<APIMessagesGet>,
) -> Result<Json<Vec<MessageResponse>>> {
    let query: APIMessagesGet = query.0;

    cmd_wrapper::get_messages(state, contact_id, query.limit, query.before)
        .await
        .map(Json)
        .map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/messages/{contact_id}/read",
    tag = "Messages",
    description = "Marks the conversation as read and sends read receipts, unless they are disabled in settings.",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
    ),
    responses(
        (status = 200, description = "Marked as read"),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_messages_read(
    State(state): State<APIAppState>,
    Path(contact_id): Path<String>,
) -> Result<()> {
    let receipts = cmd_wrapper::mark_contact_read(state.clone(), contact_id.clone()).await?;

    if !receipts.is_empty() {
        cmd_wrapper::send_read_receipts(state, contact_id, receipts).await?;
    }

    Ok(())
}

#[utoipa::path(
    get,
    path = "/messages/{contact_id}/pinned",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
    ),
    responses(
        (status = 200, description = "Pinned messages, oldest first", body = Vec<MessageResponse>),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_messages_pinned(
    State(state): State<APIAppState>,
    Path(contact_id): Path<String>,
) -> Result<Json<Vec<MessageResponse>>> {
    cmd_wrapper::get_pinned_messages(state, contact_id)
        .await
        .map(Json)
        .map_err(Into::into)
}

#[derive(Deserialize)]
pub(crate) struct APIMessagesSearch {
    q: String,
    limit: usize,
}

#[utoipa::path(
    get,
    path = "/messages/{contact_id}/search",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
        ("q" = String, Query, description = "Text to search for"),
        ("limit" = usize, Query, description = "Max results"),
    ),
    responses(
        (status = 200, description = "Matching messages", body = Vec<MessageResponse>),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_messages_search(
    State(state): State<APIAppState>,
    Path(contact_id): Path<String>,
    Query(APIMessagesSearch { q, limit }): Query<APIMessagesSearch>,
) -> Result<Json<Vec<MessageResponse>>> {
    cmd_wrapper::search_messages(state, contact_id, q, limit)
        .await
        .map(Json)
        .map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/messages/{contact_id}/{message_id}/retry",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
        ("message_id" = String, Path, description = "Message ID"),
    ),
    responses(
        (status = 200, description = "Retried message"),
        (status = 500, description = "Internal server error", body = APIError)
    )
)]
pub(crate) async fn api_message_retry(
    State(state): State<APIAppState>,
    Path((contact_id, message_id)): Path<(String, String)>,
) -> Result<()> {
    cmd_wrapper::retry_message(state, contact_id, message_id)
        .await
        .map_err(Into::into)
}

#[utoipa::path(
    post,
    path = "/messages/{contact_id}/{message_id}/reactions/{emoji}",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
        ("message_id" = String, Path, description = "Message ID"),
        ("emoji" = String, Path, description = "Emoji"),
    ),
    responses(
        (status = 200, description = "Sent reaction")
    )
)]
pub(crate) async fn api_message_reaction_add(
    State(state): State<APIAppState>,
    Path((contact_id, message_id, emoji)): Path<(String, String, String)>,
) -> Result<()> {
    cmd_wrapper::add_reaction(state, contact_id, message_id, emoji)
        .await
        .map(|_| ())
        .map_err(Into::into)
}

#[utoipa::path(
    delete,
    path = "/messages/{contact_id}/{message_id}/reactions/{emoji}",
    tag = "Messages",
    params(
        ("contact_id" = String, Path, description = "Contact ID"),
        ("message_id" = String, Path, description = "Message ID"),
        ("emoji" = String, Path, description = "Emoji"),
    ),
    responses(
        (status = 200, description = "Removed reaction")
    )
)]
pub(crate) async fn api_message_reaction_remove(
    State(state): State<APIAppState>,
    Path((contact_id, message_id, emoji)): Path<(String, String, String)>,
) -> Result<()> {
    cmd_wrapper::remove_reaction(state, contact_id, message_id, emoji)
        .await
        .map(|_| ())
        .map_err(Into::into)
}
