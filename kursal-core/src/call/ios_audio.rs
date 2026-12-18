use crate::sync::LockExt;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayAndRecord,
    AVAudioSessionModeVoiceChat, AVAudioSessionPortBuiltInReceiver,
    AVAudioSessionPortBuiltInSpeaker, AVAudioSessionPortOverride,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

static CALLKIT_ACTIVE: Mutex<bool> = Mutex::new(false);
static CALLKIT_SIGNAL: Condvar = Condvar::new();
static SELF_ACTIVE: AtomicBool = AtomicBool::new(false);
const CALLKIT_WAIT: Duration = Duration::from_millis(1500);

pub fn configure_voice_session() {
    unsafe {
        let session = AVAudioSession::sharedInstance();
        if let (Some(category), Some(mode)) = (
            AVAudioSessionCategoryPlayAndRecord,
            AVAudioSessionModeVoiceChat,
        ) {
            let _ = session.setCategory_mode_options_error(
                category,
                mode,
                AVAudioSessionCategoryOptions::AllowBluetoothHFP,
            );
        }
    }
}

pub fn activate_voice_session(speaker: bool) {
    configure_voice_session();
    if !(crate::call::ios_callkit::has_call() && wait_for_callkit()) {
        unsafe {
            let _ = AVAudioSession::sharedInstance().setActive_error(true);
        }
        SELF_ACTIVE.store(true, Ordering::Relaxed);
    }
    set_speaker(speaker);
    let session = unsafe { AVAudioSession::sharedInstance() };
    log::info!(
        "[call] ios audio session: mic={} input_available={} inputs={} rate={}",
        crate::call::ios_permission::status(crate::call::ios_permission::Media::Microphone),
        unsafe { session.isInputAvailable() },
        unsafe { session.inputNumberOfChannels() },
        unsafe { session.sampleRate() },
    );
}

fn wait_for_callkit() -> bool {
    let active = CALLKIT_ACTIVE.lock_recover();
    match CALLKIT_SIGNAL.wait_timeout_while(active, CALLKIT_WAIT, |active| !*active) {
        Ok((active, _)) => *active,
        Err(poisoned) => *poisoned.into_inner().0,
    }
}

pub(crate) fn callkit_activated() {
    *CALLKIT_ACTIVE.lock_recover() = true;
    CALLKIT_SIGNAL.notify_all();
    if SELF_ACTIVE.swap(false, Ordering::Relaxed) {
        crate::call::audio::restart_streams();
    }
}

pub(crate) fn callkit_deactivated() {
    *CALLKIT_ACTIVE.lock_recover() = false;
}

pub fn set_speaker(on: bool) {
    let port = if on {
        AVAudioSessionPortOverride::Speaker
    } else {
        AVAudioSessionPortOverride::None
    };
    unsafe {
        let _ = AVAudioSession::sharedInstance().overrideOutputAudioPort_error(port);
    }
    set_proximity_monitoring(!on);
}

pub fn headset_connected() -> bool {
    let (Some(receiver), Some(speaker)) = (unsafe { AVAudioSessionPortBuiltInReceiver }, unsafe {
        AVAudioSessionPortBuiltInSpeaker
    }) else {
        return false;
    };
    let outputs = unsafe { AVAudioSession::sharedInstance().currentRoute().outputs() };
    outputs.iter().any(|port| {
        let kind = unsafe { port.portType() };
        !kind.isEqualToString(receiver) && !kind.isEqualToString(speaker)
    })
}

pub fn deactivate_session() {
    set_proximity_monitoring(false);
    if SELF_ACTIVE.swap(false, Ordering::Relaxed) {
        unsafe {
            let _ = AVAudioSession::sharedInstance().setActive_error(false);
        }
    }
}

pub(crate) fn set_proximity_monitoring(enabled: bool) {
    DispatchQueue::main().exec_async(move || unsafe {
        let device: Option<Retained<AnyObject>> = msg_send![class!(UIDevice), currentDevice];
        if let Some(device) = device {
            let _: () = msg_send![&*device, setProximityMonitoringEnabled: enabled];
        }
    });
}
