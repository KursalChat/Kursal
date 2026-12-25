use crate::{
    Result,
    api::AppEvent,
    contacts::{Contact, PendingUpload},
    identity::UserId,
    messaging::offline::{OfflineState, confirm_stored},
    network::{
        kademlia::{KAD_CONCURRENT_VALIDATIONS, KAD_LONG_MAX_AGE},
        swarm::{SwarmCommand, put_in_dht},
    },
    storage::{Database, SharedDatabase, TABLE_CONVERSATION, get_timestamp_secs},
    sync::LockExt,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex as StdMutex},
    time::Duration,
};
use tokio::{
    sync::{mpsc::Sender, watch},
    task::JoinSet,
    time::Instant,
};

const MAX_PARALLEL_UPLOADS: usize = KAD_CONCURRENT_VALIDATIONS / 2;
const RETRY_FIRST_PAUSE_SECS: u64 = 15;
const RETRY_LONGEST_PAUSE_SECS: u64 = 10 * 60;
const RETRY_MAX_DOUBLINGS: u32 = 6;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
enum UploadStep {
    Stored,
    Acknowledged,
}

#[derive(Serialize, Deserialize, Default)]
pub struct UploadProgress(HashMap<[u8; 32], UploadStep>);

impl UploadProgress {
    fn row_key(user_id: &UserId) -> String {
        format!("upload_progress:{}", hex::encode(user_id.0))
    }

    pub fn load(db: &Database, user_id: &UserId) -> Self {
        match db.raw_read(TABLE_CONVERSATION, &Self::row_key(user_id)) {
            Ok(Some(bytes)) => bincode::deserialize(&bytes).unwrap_or_default(),
            _ => Self::default(),
        }
    }

    pub fn save(&mut self, db: &Database, user_id: &UserId, offline: &OfflineState) -> Result<()> {
        self.0.retain(|tag, _| is_pending(offline, tag));
        if self.0.is_empty() {
            return Self::delete(db, user_id);
        }
        db.raw_write(
            TABLE_CONVERSATION,
            &Self::row_key(user_id),
            &bincode::serialize(self)?,
        )?;
        Ok(())
    }

    pub fn forget_dropped(db: &Database, user_id: &UserId, offline: &OfflineState) -> Result<()> {
        let mut progress = Self::load(db, user_id);
        if progress.0.keys().all(|tag| is_pending(offline, tag)) {
            return Ok(());
        }
        progress.save(db, user_id, offline)
    }

    pub fn delete(db: &Database, user_id: &UserId) -> Result<()> {
        db.raw_delete(TABLE_CONVERSATION, &Self::row_key(user_id))
    }

    pub fn is_stored(&self, tag: &[u8; 32]) -> bool {
        self.0.get(tag) == Some(&UploadStep::Stored)
    }

    pub fn is_acknowledged(&self, tag: &[u8; 32]) -> bool {
        self.0.get(tag) == Some(&UploadStep::Acknowledged)
    }

    pub fn mark_stored(&mut self, tag: [u8; 32]) {
        self.0.insert(tag, UploadStep::Stored);
    }

    pub fn mark_acknowledged(&mut self, tag: [u8; 32]) {
        self.0.insert(tag, UploadStep::Acknowledged);
    }
}

fn is_pending(offline: &OfflineState, tag: &[u8; 32]) -> bool {
    offline.pending_bundles.iter().any(|b| b.tag == *tag)
}

static RUNNING_UPLOADS: LazyLock<StdMutex<HashSet<[u8; 32]>>> =
    LazyLock::new(|| StdMutex::new(HashSet::new()));

struct RunningUpload([u8; 32]);

impl RunningUpload {
    fn claim(tag: [u8; 32]) -> Option<Self> {
        RUNNING_UPLOADS
            .lock_recover()
            .insert(tag)
            .then(|| Self(tag))
    }
}

impl Drop for RunningUpload {
    fn drop(&mut self) {
        RUNNING_UPLOADS.lock_recover().remove(&self.0);
    }
}

static UPLOADS_WAITING: LazyLock<watch::Sender<()>> = LazyLock::new(|| watch::Sender::new(()));

pub fn wake_uploads() {
    UPLOADS_WAITING.send_replace(());
}

async fn run_upload(
    running: RunningUpload,
    user_id: UserId,
    bytes: Vec<u8>,
    cmd_tx: Sender<SwarmCommand>,
    db: SharedDatabase,
    event_tx: Sender<AppEvent>,
) -> bool {
    let tag = running.0;
    let contact_dbg = hex::encode(user_id.0);
    if !put_in_dht(&cmd_tx, tag, bytes, KAD_LONG_MAX_AGE).await {
        log::warn!("[offline] upload not stored contact={contact_dbg}");
        return false;
    }
    if let Err(err) = confirm_stored(&user_id, tag, &db, &event_tx).await {
        log::warn!("[offline] stored upload not saved contact={contact_dbg}: {err}");
        return false;
    }
    log::info!("[offline] upload stored contact={contact_dbg}");
    true
}

pub(super) fn republish(
    user_id: &UserId,
    tag: [u8; 32],
    bytes: Vec<u8>,
    cmd_tx: &Sender<SwarmCommand>,
    db: &SharedDatabase,
    event_tx: &Sender<AppEvent>,
) {
    let Some(running) = RunningUpload::claim(tag) else {
        return;
    };
    let upload = run_upload(
        running,
        user_id.clone(),
        bytes,
        cmd_tx.clone(),
        db.clone(),
        event_tx.clone(),
    );
    tokio::task::spawn_local(async move {
        if !upload.await {
            wake_uploads();
        }
    });
}

struct Retry {
    failures: u32,
    next_try: Instant,
}

impl Retry {
    fn after(previous: Option<&Retry>) -> Self {
        let failures = previous.map_or(0, |retry| retry.failures).saturating_add(1);
        let doublings = (failures - 1).min(RETRY_MAX_DOUBLINGS);
        let pause = (RETRY_FIRST_PAUSE_SECS << doublings).min(RETRY_LONGEST_PAUSE_SECS);
        Self {
            failures,
            next_try: Instant::now() + Duration::from_secs(pause),
        }
    }
}

struct Uploader {
    db: SharedDatabase,
    event_tx: Sender<AppEvent>,
    retries: HashMap<[u8; 32], Retry>,
    running: JoinSet<[u8; 32]>,
}

impl Uploader {
    fn unconfirmed(&self) -> Result<Vec<PendingUpload>> {
        let now = get_timestamp_secs()?;
        let mut progress: HashMap<UserId, UploadProgress> = HashMap::new();
        let mut uploads = Contact::pending_uploads(&self.db)?;
        uploads.retain(|upload| {
            let progress = progress
                .entry(upload.user_id.clone())
                .or_insert_with(|| UploadProgress::load(&self.db, &upload.user_id));
            !progress.is_stored(&upload.tag)
                && now.saturating_sub(upload.created_at) < KAD_LONG_MAX_AGE
        });
        Ok(uploads)
    }

    fn due(&mut self, now: Instant) -> Vec<PendingUpload> {
        let mut uploads = self.unconfirmed().unwrap_or_else(|err| {
            log::warn!("[offline] waiting uploads not read: {err}");
            Vec::new()
        });
        self.retries
            .retain(|tag, _| uploads.iter().any(|upload| upload.tag == *tag));
        uploads.retain(|upload| {
            self.retries
                .get(&upload.tag)
                .is_none_or(|retry| retry.next_try <= now)
        });
        uploads
    }

    fn start(&mut self, upload: PendingUpload, cmd_tx: &Sender<SwarmCommand>) -> Result<()> {
        let Some(running) = RunningUpload::claim(upload.tag) else {
            return Ok(());
        };
        let Some(bytes) = Contact::upload_bytes(&self.db, &upload.user_id, &upload.tag)? else {
            return Ok(());
        };
        let finished = run_upload(
            running,
            upload.user_id,
            bytes,
            cmd_tx.clone(),
            self.db.clone(),
            self.event_tx.clone(),
        );
        self.running.spawn_local(async move {
            finished.await;
            upload.tag
        });
        Ok(())
    }

    fn pause_after_try(&mut self, tag: [u8; 32]) {
        let retry = Retry::after(self.retries.get(&tag));
        self.retries.insert(tag, retry);
    }

    fn next_retry(&self, now: Instant) -> Option<Instant> {
        self.retries
            .values()
            .map(|retry| retry.next_try)
            .filter(|next_try| *next_try > now)
            .min()
    }
}

async fn sleep_until_retry(next_retry: Option<Instant>) {
    match next_retry {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

pub(crate) async fn run_uploads(
    db: SharedDatabase,
    current_swarm: impl AsyncFn() -> Sender<SwarmCommand>,
    event_tx: Sender<AppEvent>,
    mut online: watch::Receiver<bool>,
) {
    let mut waiting = UPLOADS_WAITING.subscribe();
    let mut uploader = Uploader {
        db,
        event_tx,
        retries: HashMap::new(),
        running: JoinSet::new(),
    };

    loop {
        let mut next_retry = None;
        if *online.borrow_and_update() {
            let now = Instant::now();
            let due = uploader.due(now);
            next_retry = uploader.next_retry(now);
            if !due.is_empty() {
                let cmd_tx = current_swarm().await;
                for upload in due {
                    if uploader.running.len() >= MAX_PARALLEL_UPLOADS {
                        break;
                    }
                    if let Err(err) = uploader.start(upload, &cmd_tx) {
                        log::warn!("[offline] upload not started: {err}");
                    }
                }
            }
        }

        tokio::select! {
            changed = online.changed() => {
                if changed.is_err() {
                    return;
                }
                uploader.retries.clear();
            }
            Ok(()) = waiting.changed() => {}
            Some(Ok(tag)) = uploader.running.join_next() => uploader.pause_after_try(tag),
            () = sleep_until_retry(next_retry) => {}
        }
    }
}
