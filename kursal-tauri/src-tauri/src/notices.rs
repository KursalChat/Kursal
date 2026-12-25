use kursal_core::{notice::Notice, sync::LockExt};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

const REPEAT_AFTER: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Notices(Mutex<NoticeQueue>);

#[derive(Default)]
struct NoticeQueue {
    page_ready: bool,
    pending: Vec<Notice>,
    recent: Vec<(Notice, Instant)>,
}

impl NoticeQueue {
    fn is_repeat(&mut self, notice: &Notice) -> bool {
        self.recent.retain(|(_, at)| at.elapsed() < REPEAT_AFTER);
        if self.recent.iter().any(|(seen, _)| seen == notice) || self.pending.contains(notice) {
            return true;
        }
        self.recent.push((notice.clone(), Instant::now()));

        false
    }
}

pub fn raise(app: &AppHandle, notice: &Notice) -> bool {
    let notices = app.state::<Notices>();
    let mut queue = notices.0.lock_recover();
    if queue.is_repeat(notice) {
        return false;
    }

    log::warn!("[notice] {} {:?}", notice.code, notice.params);
    if queue.page_ready {
        app.emit("notice", notice).ok();
    } else {
        queue.pending.push(notice.clone());
    }

    true
}

#[tauri::command]
pub async fn notices_ready(app: AppHandle) {
    let notices = app.state::<Notices>();
    let mut queue = notices.0.lock_recover();
    queue.page_ready = true;
    for notice in queue.pending.drain(..) {
        app.emit("notice", notice).ok();
    }
}
