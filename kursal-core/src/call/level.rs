use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

const FLOOR_DB: f32 = -45.0;
const CEILING_DB: f32 = -18.0;
const RELEASE_PER_FRAME: f32 = 0.93;
const SILENCE: f32 = 0.02;

pub fn rms(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let sum: f32 = frame.iter().map(|&s| f32::from(s) * f32::from(s)).sum();
    (sum / frame.len() as f32).sqrt() / 32768.0
}

pub fn loudness(rms: f32) -> f32 {
    if rms <= 0.0 {
        return 0.0;
    }
    ((20.0 * rms.log10() - FLOOR_DB) / (CEILING_DB - FLOOR_DB)).clamp(0.0, 1.0)
}

#[derive(Default)]
pub struct LevelMeter {
    level: f32,
}

impl LevelMeter {
    pub fn update(&mut self, frame: &[i16]) -> f32 {
        self.settle(loudness(rms(frame)))
    }

    pub fn decay(&mut self) -> f32 {
        self.settle(0.0)
    }

    fn settle(&mut self, target: f32) -> f32 {
        let level = target.max(self.level * RELEASE_PER_FRAME);
        self.level = if level < SILENCE { 0.0 } else { level };
        self.level
    }
}

#[derive(Clone, Default)]
pub struct SharedLevel(Arc<AtomicU32>);

impl SharedLevel {
    pub fn store(&self, level: f32) {
        self.0.store(level.to_bits(), Ordering::Relaxed);
    }

    pub fn load(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}
