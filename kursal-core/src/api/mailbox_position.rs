use crate::MapKursalResult;
use crate::{
    KursalError, Result,
    api::{AppEvent, PollTrigger, poll_contact_offline, poll_offline::POLL_WINDOW, send_message},
    contacts::Contact,
    identity::UserId,
    messaging::{
        enums::{KursalMessage, MailboxPosition},
        offline::{catch_up_recv, update_offline},
    },
    network::swarm::{SwarmCommand, is_peer_connected},
    storage::SharedDatabase,
    sync::LockExt,
};
use libp2p::PeerId;
use std::{
    collections::HashMap,
    str::FromStr,
    sync::{LazyLock, Mutex as StdMutex},
};
use tokio::sync::mpsc::Sender;

static ANNOUNCED_POSITIONS: LazyLock<StdMutex<HashMap<UserId, u64>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

fn claim_announcement(contact_id: &UserId, next_slot: u64) -> bool {
    let previous = ANNOUNCED_POSITIONS
        .lock_recover()
        .insert(contact_id.clone(), next_slot);
    previous != Some(next_slot)
}

pub fn forget_announced_position(contact_id: &UserId) {
    ANNOUNCED_POSITIONS.lock_recover().remove(contact_id);
}

pub async fn announce_mailbox_position(
    contact_id: &UserId,
    db: SharedDatabase,
    cmd_tx: &Sender<SwarmCommand>,
) -> Result<()> {
    let Some(contact) = Contact::load(&db, contact_id)? else {
        return Ok(());
    };
    let peer_id = PeerId::from_str(&contact.peer_id).ok_kursal(KursalError::Storage)?;
    let next_slot = contact.offline.send_counter;
    if contact.blocked || next_slot == 0 || !claim_announcement(contact_id, next_slot) {
        return Ok(());
    }

    let position = KursalMessage::MailboxPosition(MailboxPosition { next_slot });
    let sent = send_message(position, &contact, db, cmd_tx, None).await;
    if sent.is_err() || !is_peer_connected(cmd_tx, peer_id).await {
        forget_announced_position(contact_id);
    }

    sent.map(|_| ())
}

pub async fn apply_mailbox_position(
    contact: &Contact,
    next_slot: u64,
    db: SharedDatabase,
    cmd_tx: &Sender<SwarmCommand>,
    event_tx: &Sender<AppEvent>,
) -> Result<()> {
    if next_slot <= contact.offline.recv_counter {
        return Ok(());
    }

    let had_unreachable_slots = update_offline(&db, &contact.user_id, |o| {
        let end_of_window = o.recv_counter.saturating_add(POLL_WINDOW);
        catch_up_recv(o, next_slot)?;
        Ok(next_slot > end_of_window)
    })
    .await?
    .unwrap_or(false);

    if !had_unreachable_slots {
        return Ok(());
    }

    log::info!(
        "[offline] contact={} is at slot {next_slot}, catching up",
        hex::encode(contact.user_id.0)
    );
    poll_contact_offline(
        contact.user_id.clone(),
        cmd_tx.clone(),
        db,
        event_tx.clone(),
        PollTrigger::CaughtUp,
    )
    .await
}
