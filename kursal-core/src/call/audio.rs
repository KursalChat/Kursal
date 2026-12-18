#[cfg(target_os = "android")]
use crate::call::android_audio::build_streams;
use crate::{KursalError, Result};
#[cfg(not(target_os = "android"))]
use cpal::traits::StreamTrait;
use cpal::traits::{DeviceTrait, HostTrait};
#[cfg(not(target_os = "android"))]
use cpal::{BufferSize, StreamConfig};
use ringbuf::traits::Split;
#[cfg(not(target_os = "android"))]
use ringbuf::traits::{Consumer, Producer};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub(crate) type SharedProd = Arc<Mutex<HeapProd<i16>>>;
pub(crate) type SharedCons = Arc<Mutex<HeapCons<i16>>>;
pub type AudioIo = (AudioHandle, HeapProd<i16>, HeapCons<i16>);

const READY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default, Clone)]
struct DeviceSel {
    input: Option<String>,
    output: Option<String>,
}

static SELECTED: OnceLock<Mutex<DeviceSel>> = OnceLock::new();
static DEVICE_GEN: AtomicU64 = AtomicU64::new(0);
static AUDIO_THREAD: Mutex<Option<std::thread::Thread>> = Mutex::new(None);
static SPEAKER: AtomicBool = AtomicBool::new(false);

fn wake_audio_thread() {
    if let Ok(t) = AUDIO_THREAD.lock()
        && let Some(t) = t.as_ref()
    {
        t.unpark();
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub(crate) fn restart_streams() {
    DEVICE_GEN.fetch_add(1, Ordering::Relaxed);
    wake_audio_thread();
}

pub fn set_speaker(on: bool) {
    SPEAKER.store(on, Ordering::Relaxed);
    #[cfg(target_os = "android")]
    crate::call::android_audio::set_speaker(on);
    #[cfg(target_os = "ios")]
    crate::call::ios_audio::set_speaker(on);
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn prefer_speaker() -> bool {
    #[cfg(target_os = "android")]
    let headset = crate::call::android_audio::headset_connected();
    #[cfg(target_os = "ios")]
    let headset = crate::call::ios_audio::headset_connected();
    if !headset {
        set_speaker(true);
    }
    !headset
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn prefer_speaker() -> bool {
    false
}

pub fn reset_speaker() {
    SPEAKER.store(false, Ordering::Relaxed);
    #[cfg(target_os = "ios")]
    crate::call::ios_audio::set_proximity_monitoring(false);
}

fn begin_voice_session() {
    #[cfg(target_os = "android")]
    crate::call::android_audio::activate_voice_session(SPEAKER.load(Ordering::Relaxed));
    #[cfg(target_os = "ios")]
    crate::call::ios_audio::activate_voice_session(SPEAKER.load(Ordering::Relaxed));
}

fn end_voice_session() {
    SPEAKER.store(false, Ordering::Relaxed);
    #[cfg(target_os = "android")]
    crate::call::android_audio::deactivate_session();
    #[cfg(target_os = "ios")]
    crate::call::ios_audio::deactivate_session();
}

fn selected() -> &'static Mutex<DeviceSel> {
    SELECTED.get_or_init(|| Mutex::new(DeviceSel::default()))
}

fn current_sel() -> DeviceSel {
    match selected().lock() {
        Ok(s) => s.clone(),
        Err(_) => DeviceSel::default(),
    }
}

#[allow(clippy::cast_possible_truncation)]
pub(crate) fn to_i16_sample(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * 32767.0) as i16
}

#[derive(serde::Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevices {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub selected_input: Option<String>,
    pub selected_output: Option<String>,
}

fn device_name(device: &cpal::Device) -> Option<String> {
    device
        .description()
        .ok()
        .map(|description| description.name().to_string())
        .filter(|name| !name.trim().is_empty())
}

fn device_names<I>(devices: std::result::Result<I, cpal::Error>) -> Vec<String>
where
    I: Iterator<Item = cpal::Device>,
{
    let mut names: Vec<_> = match devices {
        Ok(devices) => devices.filter_map(|device| device_name(&device)).collect(),
        Err(error) => {
            log::warn!("[call] audio device enumeration failed: {error}");
            Vec::new()
        }
    };
    names.sort_unstable();
    names.dedup();
    names
}

pub fn list_devices() -> AudioDevices {
    let host = cpal::default_host();
    let inputs = device_names(host.input_devices());
    let outputs = device_names(host.output_devices());
    let sel = current_sel();
    AudioDevices {
        selected_input: sel.input.filter(|name| inputs.contains(name)),
        selected_output: sel.output.filter(|name| outputs.contains(name)),
        inputs,
        outputs,
    }
}

pub fn set_input_device(name: Option<String>) {
    if let Ok(mut sel) = selected().lock() {
        sel.input = name;
    }
    DEVICE_GEN.fetch_add(1, Ordering::Relaxed);
    wake_audio_thread();
}

pub fn set_output_device(name: Option<String>) {
    if let Ok(mut sel) = selected().lock() {
        sel.output = name;
    }
    DEVICE_GEN.fetch_add(1, Ordering::Relaxed);
    wake_audio_thread();
}

pub struct AudioHandle {
    stop: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    deafened: Arc<AtomicBool>,
}

impl AudioHandle {
    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    pub fn set_deafened(&self, deafened: bool) {
        self.deafened.store(deafened, Ordering::Relaxed);
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn is_deafened(&self) -> bool {
        self.deafened.load(Ordering::Relaxed)
    }
}

impl Drop for AudioHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        wake_audio_thread();
        end_voice_session();
    }
}

pub fn start(sample_rate: u32, muted: bool, deafened: bool) -> Result<AudioIo> {
    begin_voice_session();

    let capacity = sample_rate as usize;
    let (cap_prod, cap_cons) = HeapRb::<i16>::new(capacity).split();
    let (play_prod, play_cons) = HeapRb::<i16>::new(capacity).split();
    let stop = Arc::new(AtomicBool::new(false));
    let muted = Arc::new(AtomicBool::new(muted));
    let deafened = Arc::new(AtomicBool::new(deafened));
    let cap_prod: SharedProd = Arc::new(Mutex::new(cap_prod));
    let play_cons: SharedCons = Arc::new(Mutex::new(play_cons));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();

    {
        let stop = stop.clone();
        let muted = muted.clone();
        let deafened = deafened.clone();
        let cap_prod = cap_prod.clone();
        let play_cons = play_cons.clone();
        std::thread::spawn(move || {
            audio_loop(
                sample_rate,
                cap_prod,
                play_cons,
                muted,
                deafened,
                stop,
                ready_tx,
            );
        });
    }

    match ready_rx.recv_timeout(READY_TIMEOUT) {
        Ok(Ok(())) => Ok((
            AudioHandle {
                stop,
                muted,
                deafened,
            },
            play_prod,
            cap_cons,
        )),
        Ok(Err(e)) => {
            end_voice_session();
            Err(e)
        }
        Err(RecvTimeoutError::Timeout) => {
            stop.store(true, Ordering::Relaxed);
            end_voice_session();
            Err(KursalError::Network("audio device did not start".into()))
        }
        Err(e) => {
            end_voice_session();
            Err(KursalError::Network(format!("audio thread failed: {e}")))
        }
    }
}

fn audio_loop(
    sample_rate: u32,
    cap_prod: SharedProd,
    play_cons: SharedCons,
    muted: Arc<AtomicBool>,
    deafened: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    ready_tx: std::sync::mpsc::Sender<Result<()>>,
) {
    if let Ok(mut t) = AUDIO_THREAD.lock() {
        *t = Some(std::thread::current());
    }
    let mut announced = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let generation = DEVICE_GEN.load(Ordering::Relaxed);
        match build_streams(sample_rate, &cap_prod, &play_cons, &muted, &deafened) {
            Ok(_streams) => {
                if !announced {
                    let _ = ready_tx.send(Ok(()));
                    announced = true;
                }
                while !stop.load(Ordering::Relaxed)
                    && DEVICE_GEN.load(Ordering::Relaxed) == generation
                {
                    std::thread::park();
                }
            }
            Err(e) => {
                if !announced {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
                log::error!("[call] audio device switch failed: {e}");
                while !stop.load(Ordering::Relaxed)
                    && DEVICE_GEN.load(Ordering::Relaxed) == generation
                {
                    std::thread::park();
                }
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
struct PushResampler {
    step: f64,
    pos: f64,
    prev: f32,
}

#[cfg(not(target_os = "android"))]
impl PushResampler {
    fn new(src_rate: u32, dst_rate: u32) -> Self {
        Self {
            step: f64::from(src_rate) / f64::from(dst_rate),
            pos: 0.0,
            prev: 0.0,
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn push(&mut self, sample: f32, mut emit: impl FnMut(f32)) {
        while self.pos < 1.0 {
            let v = self.prev + (sample - self.prev) * self.pos as f32;
            emit(v);
            self.pos += self.step;
        }
        self.pos -= 1.0;
        self.prev = sample;
    }
}

#[cfg(not(target_os = "android"))]
struct PullResampler {
    step: f64,
    pos: f64,
    a: f32,
    b: f32,
}

#[cfg(not(target_os = "android"))]
impl PullResampler {
    fn new(src_rate: u32, dst_rate: u32) -> Self {
        Self {
            step: f64::from(src_rate) / f64::from(dst_rate),
            pos: 1.0,
            a: 0.0,
            b: 0.0,
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn pull(&mut self, mut next_src: impl FnMut() -> f32) -> f32 {
        while self.pos >= 1.0 {
            self.pos -= 1.0;
            self.a = self.b;
            self.b = next_src();
        }
        let v = self.a + (self.b - self.a) * self.pos as f32;
        self.pos += self.step;
        v
    }
}

#[cfg(not(target_os = "android"))]
fn build_input(
    device: &cpal::Device,
    channels: u16,
    rate: u32,
    codec_rate: u32,
    cap_prod: &SharedProd,
    muted: &Arc<AtomicBool>,
) -> Result<cpal::Stream> {
    let channels = channels.max(1);
    let in_channels = usize::from(channels);
    let config = StreamConfig {
        channels,
        sample_rate: rate,
        buffer_size: BufferSize::Default,
    };
    let cap = cap_prod.clone();
    let mute_flag = muted.clone();
    let mut resampler = PushResampler::new(rate, codec_rate);
    device
        .build_input_stream(
            config,
            move |data: &[f32], _| {
                let m = mute_flag.load(Ordering::Relaxed);
                if let Ok(mut prod) = cap.lock() {
                    for frame in data.chunks_exact(in_channels) {
                        let mono = frame.iter().sum::<f32>() / in_channels as f32;
                        resampler.push(mono, |v| {
                            let s = if m { 0 } else { to_i16_sample(v) };
                            let _ = prod.try_push(s);
                        });
                    }
                }
            },
            |err| log::error!("[call] input stream error: {err}"),
            None,
        )
        .map_err(|e| KursalError::Network(format!("build input stream: {e}")))
}

#[cfg(not(target_os = "android"))]
fn build_streams(
    codec_rate: u32,
    cap_prod: &SharedProd,
    play_cons: &SharedCons,
    muted: &Arc<AtomicBool>,
    deafened: &Arc<AtomicBool>,
) -> Result<(cpal::Stream, cpal::Stream)> {
    let host = cpal::default_host();
    let sel = current_sel();

    let input = sel
        .input
        .as_deref()
        .and_then(|n| {
            host.input_devices()
                .ok()
                .and_then(|mut it| it.find(|d| device_name(d).as_deref() == Some(n)))
        })
        .or_else(|| host.default_input_device())
        .ok_or_else(|| KursalError::Network("no input audio device".into()))?;
    let output = sel
        .output
        .as_deref()
        .and_then(|n| {
            host.output_devices()
                .ok()
                .and_then(|mut it| it.find(|d| device_name(d).as_deref() == Some(n)))
        })
        .or_else(|| host.default_output_device())
        .ok_or_else(|| KursalError::Network("no output audio device".into()))?;

    let in_default = input
        .default_input_config()
        .map_err(|e| KursalError::Network(format!("input config: {e}")))?;
    let out_default = output
        .default_output_config()
        .map_err(|e| KursalError::Network(format!("output config: {e}")))?;

    let in_rate = in_default.sample_rate();
    let out_rate = out_default.sample_rate();
    let out_channels = usize::from(out_default.channels().max(1));

    let out_config = StreamConfig {
        channels: out_default.channels().max(1),
        sample_rate: out_rate,
        buffer_size: BufferSize::Default,
    };

    let in_ch = in_default.channels().max(1);
    let input_stream = match build_input(&input, 1, in_rate, codec_rate, cap_prod, muted) {
        Ok(s) => s,
        Err(e) if in_ch != 1 => {
            log::warn!("[call] mono capture failed ({e}); trying {in_ch}ch");
            build_input(&input, in_ch, in_rate, codec_rate, cap_prod, muted)?
        }
        Err(e) => return Err(e),
    };

    let play = play_cons.clone();
    let deaf_flag = deafened.clone();
    let mut out_resampler = PullResampler::new(codec_rate, out_rate);
    let output_stream = output
        .build_output_stream(
            out_config,
            move |data: &mut [f32], _| {
                let d = deaf_flag.load(Ordering::Relaxed);
                if let Ok(mut cons) = play.lock() {
                    let mut frames = data.chunks_exact_mut(out_channels);
                    for frame in frames.by_ref() {
                        let v =
                            out_resampler.pull(|| f32::from(cons.try_pop().unwrap_or(0)) / 32768.0);
                        let v = if d { 0.0 } else { v };
                        for s in frame.iter_mut() {
                            *s = v;
                        }
                    }
                    frames.into_remainder().fill(0.0);
                } else {
                    data.fill(0.0);
                }
            },
            |err| log::error!("[call] output stream error: {err}"),
            None,
        )
        .map_err(|e| KursalError::Network(format!("build output stream: {e}")))?;

    input_stream
        .play()
        .map_err(|e| KursalError::Network(format!("play input: {e}")))?;
    output_stream
        .play()
        .map_err(|e| KursalError::Network(format!("play output: {e}")))?;

    Ok((input_stream, output_stream))
}
