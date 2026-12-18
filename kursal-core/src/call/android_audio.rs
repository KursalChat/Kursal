use crate::call::android_jni::{app_context, jvm_err, load_class, with_env};
use crate::call::audio::{SharedCons, SharedProd, restart_streams};
use crate::{KursalError, Result};
use jni::objects::JValue;
use jni::{jni_sig, jni_str};
use ndk::audio::{
    AudioCallbackResult, AudioContentType, AudioDirection, AudioError, AudioFormat,
    AudioInputPreset, AudioPerformanceMode, AudioStream, AudioStreamBuilder, AudioUsage,
};
use ringbuf::traits::{Consumer, Producer};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const CLASS: &str = "chat.kursal.CallAudio";

pub fn activate_voice_session(speaker: bool) {
    let result = with_env(|env| {
        let class = load_class(env, CLASS)?;
        let context = app_context(env);
        env.call_static_method(
            class,
            jni_str!("start"),
            jni_sig!("(Landroid/content/Context;Z)V"),
            &[JValue::Object(&context), JValue::Bool(speaker)],
        )
        .map_err(|e| jvm_err(env, "CallAudio.start", e))?;
        Ok(())
    });
    if let Err(e) = result {
        log::warn!("[call] voice session start failed: {e}");
    }
}

pub fn set_speaker(on: bool) {
    let result = with_env(|env| {
        let class = load_class(env, CLASS)?;
        env.call_static_method(
            class,
            jni_str!("setSpeaker"),
            jni_sig!("(Z)V"),
            &[JValue::Bool(on)],
        )
        .map_err(|e| jvm_err(env, "CallAudio.setSpeaker", e))?;
        Ok(())
    });
    if let Err(e) = result {
        log::warn!("[call] speaker switch failed: {e}");
    }
}

pub fn headset_connected() -> bool {
    let result = with_env(|env| {
        let class = load_class(env, CLASS)?;
        let context = app_context(env);
        env.call_static_method(
            class,
            jni_str!("headsetConnected"),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(&context)],
        )
        .map_err(|e| jvm_err(env, "CallAudio.headsetConnected", e))?
        .z()
        .map_err(|e| anyhow::anyhow!("CallAudio.headsetConnected result: {e:?}"))
    });
    result.unwrap_or_else(|e| {
        log::warn!("[call] headset check failed: {e}");
        false
    })
}

pub fn deactivate_session() {
    let result = with_env(|env| {
        let class = load_class(env, CLASS)?;
        env.call_static_method(class, jni_str!("stop"), jni_sig!("()V"), &[])
            .map_err(|e| jvm_err(env, "CallAudio.stop", e))?;
        Ok(())
    });
    if let Err(e) = result {
        log::warn!("[call] voice session stop failed: {e}");
    }
}

pub struct VoiceStreams {
    input: AudioStream,
    output: AudioStream,
}

impl Drop for VoiceStreams {
    fn drop(&mut self) {
        let _ = self.input.request_stop();
        let _ = self.output.request_stop();
    }
}

fn voice_builder(direction: AudioDirection, rate: i32) -> Result<AudioStreamBuilder> {
    let builder = AudioStreamBuilder::new()
        .map_err(|e| KursalError::Network(format!("audio builder: {e:?}")))?
        .direction(direction)
        .performance_mode(AudioPerformanceMode::LowLatency)
        .format(AudioFormat::PCM_I16)
        .channel_count(1)
        .sample_rate(rate)
        .error_callback(Box::new(|_, error| {
            log::warn!("[call] audio stream error: {error:?}");
            if error == AudioError::Disconnected {
                restart_streams();
            }
        }));
    Ok(builder)
}

fn open(builder: AudioStreamBuilder, rate: i32) -> Result<AudioStream> {
    let stream = builder
        .open_stream()
        .map_err(|e| KursalError::Network(format!("open audio stream: {e:?}")))?;
    if stream.sample_rate() != rate
        || stream.channel_count() != 1
        || stream.format() != AudioFormat::PCM_I16
    {
        return Err(KursalError::Network(format!(
            "audio stream opened as {}Hz {}ch {:?}",
            stream.sample_rate(),
            stream.channel_count(),
            stream.format()
        )));
    }
    Ok(stream)
}

pub fn build_streams(
    codec_rate: u32,
    cap_prod: &SharedProd,
    play_cons: &SharedCons,
    muted: &Arc<AtomicBool>,
    deafened: &Arc<AtomicBool>,
) -> Result<VoiceStreams> {
    let rate = i32::try_from(codec_rate)
        .map_err(|_| KursalError::Network(format!("unsupported sample rate {codec_rate}")))?;

    let cap = cap_prod.clone();
    let mute_flag = muted.clone();
    let input = open(
        voice_builder(AudioDirection::Input, rate)?
            .input_preset(AudioInputPreset::VoiceCommunication)
            .data_callback(Box::new(move |_, data, frames| {
                let frames = usize::try_from(frames).unwrap_or(0);
                if frames == 0 {
                    return AudioCallbackResult::Continue;
                }
                let samples = unsafe { std::slice::from_raw_parts(data.cast::<i16>(), frames) };
                if let Ok(mut prod) = cap.lock() {
                    if mute_flag.load(Ordering::Relaxed) {
                        prod.push_iter(std::iter::repeat_n(0, frames));
                    } else {
                        prod.push_slice(samples);
                    }
                }
                AudioCallbackResult::Continue
            })),
        rate,
    )?;

    let play = play_cons.clone();
    let deaf_flag = deafened.clone();
    let output = open(
        voice_builder(AudioDirection::Output, rate)?
            .usage(AudioUsage::VoiceCommunication)
            .content_type(AudioContentType::Speech)
            .data_callback(Box::new(move |_, data, frames| {
                let frames = usize::try_from(frames).unwrap_or(0);
                if frames == 0 {
                    return AudioCallbackResult::Continue;
                }
                let out = unsafe { std::slice::from_raw_parts_mut(data.cast::<i16>(), frames) };
                let filled = match play.lock() {
                    Ok(mut cons) => cons.pop_slice(out),
                    Err(_) => 0,
                };
                if deaf_flag.load(Ordering::Relaxed) {
                    out.fill(0);
                } else {
                    out[filled..].fill(0);
                }
                AudioCallbackResult::Continue
            })),
        rate,
    )?;

    let streams = VoiceStreams { input, output };
    streams
        .input
        .request_start()
        .map_err(|e| KursalError::Network(format!("start input: {e:?}")))?;
    streams
        .output
        .request_start()
        .map_err(|e| KursalError::Network(format!("start output: {e:?}")))?;
    Ok(streams)
}
