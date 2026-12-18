use crate::api::{AppEvent, CoreCommand};
use crate::contacts::Contact;
use crate::storage::SharedDatabase;
use std::sync::OnceLock;
use tokio::sync::mpsc;

#[cfg(target_os = "android")]
pub(crate) use crate::call::android_call::{connected, ended, incoming, outgoing, set_muted};
#[cfg(target_os = "ios")]
pub(crate) use crate::call::ios_callkit::{connected, ended, incoming, outgoing, set_muted};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) use desktop::{connected, ended, incoming, outgoing, set_muted};

static CORE: OnceLock<mpsc::Sender<CoreCommand>> = OnceLock::new();
static EVENTS: OnceLock<mpsc::Sender<AppEvent>> = OnceLock::new();

pub fn init(core_cmd_tx: mpsc::Sender<CoreCommand>, app_event_tx: mpsc::Sender<AppEvent>) {
    let _ = CORE.set(core_cmd_tx);
    let _ = EVENTS.set(app_event_tx);
    #[cfg(target_os = "ios")]
    crate::call::ios_callkit::init();
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub(crate) fn native_ui_failed(call_id: [u8; 16]) {
    let Some(tx) = EVENTS.get() else {
        return;
    };
    let event = AppEvent::CallNativeUiFailed {
        call_id: crate::messaging::enums::MessageId(call_id),
    };
    if let Err(e) = tx.try_send(event) {
        log::warn!("[call] native call UI fallback dropped: {e}");
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
#[derive(Clone, Copy, Debug)]
pub(crate) enum NativeAction {
    Answer,
    Decline,
    Hangup,
    #[cfg(target_os = "ios")]
    Mute(bool),
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub(crate) fn dispatch(action: NativeAction) {
    let Some(tx) = CORE.get() else {
        return;
    };
    let (reply, _) = tokio::sync::oneshot::channel();
    let command = match action {
        NativeAction::Answer => CoreCommand::AcceptCall { reply },
        NativeAction::Decline => CoreCommand::DeclineCall { reply },
        NativeAction::Hangup => CoreCommand::HangupCall { reply },
        #[cfg(target_os = "ios")]
        NativeAction::Mute(muted) => CoreCommand::SetMute { muted, reply },
    };
    if let Err(e) = tx.try_send(command) {
        log::warn!("[call] native call action {action:?} dropped: {e}");
    }
}

pub(crate) fn caller_name(db: &SharedDatabase, contact: &Contact) -> String {
    match crate::storage::get_notification_preview(&db.0).as_str() {
        "content" | "sender" => {
            crate::storage::get_contact_alias(&db.0, &hex::encode(contact.user_id.0))
                .unwrap_or_else(|| contact.display_name.clone())
        }
        _ => "Kursal".to_string(),
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use crate::messaging::enums::MessageId;

    pub(crate) fn incoming(_call_id: MessageId, _caller: &str) -> bool {
        false
    }

    pub(crate) fn outgoing(_call_id: MessageId, _callee: &str) {}

    pub(crate) fn connected(_call_id: MessageId) {}

    pub(crate) fn ended(_call_id: MessageId, _local: bool) {}

    pub(crate) fn set_muted(_muted: bool) {}
}
