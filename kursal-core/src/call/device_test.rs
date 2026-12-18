use crate::api::AppEvent;
use crate::call::audio::{self, AudioHandle};
use crate::call::capture::{self, CaptureConfig};
use crate::call::level::LevelMeter;
use crate::dto::CameraPreviewDto;
use crate::storage::SharedDatabase;
use crate::{KursalError, Result};
use ringbuf::traits::{Consumer, Observer, Producer};
use ringbuf::{HeapCons, HeapProd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;

const FRAME_MS: u64 = 20;
const RECORD_FRAMES: usize = 250;
const PLAYBACK_LEAD_FRAMES: usize = 5;
const DRAIN_TICKS: usize = 25;
const LEVEL_EVERY_FRAMES: u32 = 3;

struct AudioTest {
    stop: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

static AUDIO_TEST: Mutex<Option<AudioTest>> = Mutex::const_new(None);
static CAMERA_TEST: Mutex<bool> = Mutex::const_new(false);

async fn ensure_no_call() -> Result<()> {
    if crate::call::manager::has_call().await {
        return Err(KursalError::Network("already in a call".into()));
    }
    Ok(())
}

pub async fn start_audio_test(
    db: SharedDatabase,
    app_event_tx: mpsc::Sender<AppEvent>,
) -> Result<()> {
    let mut slot = AUDIO_TEST.lock().await;
    finish(slot.take()).await;
    ensure_no_call().await?;

    let sample_rate = crate::storage::get_call_sample_rate(&db);
    audio::prefer_speaker();
    let (handle, play, cap) =
        tokio::task::spawn_blocking(move || audio::start(sample_rate, false, false))
            .await
            .map_err(|e| KursalError::Network(format!("audio task: {e}")))??;

    let stop = Arc::new(AtomicBool::new(false));
    let frame = (sample_rate / 50) as usize;
    let task = tokio::spawn(run_audio_test(
        handle,
        play,
        cap,
        frame,
        stop.clone(),
        app_event_tx,
    ));
    *slot = Some(AudioTest { stop, task });
    Ok(())
}

pub async fn stop_audio_test() {
    let mut slot = AUDIO_TEST.lock().await;
    finish(slot.take()).await;
}

async fn finish(test: Option<AudioTest>) {
    if let Some(test) = test {
        test.stop.store(true, Ordering::Relaxed);
        let _ = test.task.await;
    }
}

fn emit(app_event_tx: &mpsc::Sender<AppEvent>, phase: &str, level: f32) {
    let _ = app_event_tx.try_send(AppEvent::AudioTest {
        phase: phase.to_string(),
        level,
    });
}

async fn run_audio_test(
    _audio: AudioHandle,
    mut play: HeapProd<i16>,
    mut cap: HeapCons<i16>,
    frame: usize,
    stop: Arc<AtomicBool>,
    app_event_tx: mpsc::Sender<AppEvent>,
) {
    let running = || !stop.load(Ordering::Relaxed);
    let mut ticker = tokio::time::interval(Duration::from_millis(FRAME_MS));
    let mut meter = LevelMeter::default();
    let mut tick: u32 = 0;
    let mut buf = vec![0i16; frame];
    let limit = frame * RECORD_FRAMES;
    let mut recording = Vec::with_capacity(limit);

    while running() && recording.len() < limit {
        ticker.tick().await;
        let mut level = None;
        while cap.occupied_len() >= frame && recording.len() < limit {
            cap.pop_slice(&mut buf);
            level = Some(meter.update(&buf));
            recording.extend_from_slice(&buf);
        }
        let level = level.unwrap_or_else(|| meter.decay());
        tick += 1;
        if tick.is_multiple_of(LEVEL_EVERY_FRAMES) {
            emit(&app_event_tx, "recording", level);
        }
    }

    let mut pos = 0;
    while running() && pos < recording.len() {
        ticker.tick().await;
        cap.clear();
        let mut level = None;
        while pos < recording.len() && play.occupied_len() < frame * PLAYBACK_LEAD_FRAMES {
            let end = (pos + frame).min(recording.len());
            level = Some(meter.update(&recording[pos..end]));
            play.push_slice(&recording[pos..end]);
            pos = end;
        }
        let level = level.unwrap_or_else(|| meter.decay());
        tick += 1;
        if tick.is_multiple_of(LEVEL_EVERY_FRAMES) {
            emit(&app_event_tx, "playing", level);
        }
    }

    for _ in 0..DRAIN_TICKS {
        if !running() || play.is_empty() {
            break;
        }
        ticker.tick().await;
    }
    let _ = app_event_tx
        .send(AppEvent::AudioTest {
            phase: "done".to_string(),
            level: 0.0,
        })
        .await;
}

pub async fn start_camera_test(
    db: SharedDatabase,
    camera_id: Option<String>,
) -> Result<CameraPreviewDto> {
    let mut active = CAMERA_TEST.lock().await;
    ensure_no_call().await?;

    let quality = crate::storage::get_video_quality(&db.0);
    let camera_id = camera_id.or_else(capture::selected_camera);
    capture::set_runtime(tokio::runtime::Handle::current());
    *active = false;
    let format =
        tokio::task::spawn_blocking(move || capture::start(CaptureConfig { quality, camera_id }))
            .await
            .map_err(|e| KursalError::Misc(anyhow::anyhow!("video capture task: {e}")))
            .and_then(|result| result)
            .inspect_err(|_| crate::call::video::clear_local_forwarder())?;
    *active = true;
    capture::request_keyframe();

    Ok(CameraPreviewDto {
        codec: format.codec,
        width: format.width,
        height: format.height,
        camera_id: format.camera_id,
    })
}

pub async fn stop_camera_test() {
    let mut active = CAMERA_TEST.lock().await;
    if std::mem::take(&mut *active) {
        let _ = tokio::task::spawn_blocking(capture::stop).await;
        crate::call::video::clear_local_forwarder();
    }
}

pub(crate) async fn hand_camera_to_call() {
    *CAMERA_TEST.lock().await = false;
}
