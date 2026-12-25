import { log } from '#lib/utils/log.js';

export type SoundName = 'ringtone';

const SOURCES: Record<SoundName, string> = {
  ringtone: '/sounds/ringtone.mp3',
};

const VOLUMES: Partial<Record<SoundName, number>> = {};

type PlayOptions = { loop?: boolean; volume?: number };

// Web Audio, not <audio>: a media element registers with the OS as playing
// media, which gives a sound effect lock screen play and pause controls.
let ctx: AudioContext | null = null;
const buffers = new Map<SoundName, Promise<AudioBuffer>>();
const wantedLoops = new Set<SoundName>();
const looping = new Map<SoundName, AudioBufferSourceNode>();
const playing = new Set<AudioBufferSourceNode>();

function context(): AudioContext {
  ctx ??= new AudioContext();
  return ctx;
}

function load(name: SoundName): Promise<AudioBuffer> {
  let buffer = buffers.get(name);
  if (!buffer) {
    buffer = fetch(SOURCES[name])
      .then((res) => res.arrayBuffer())
      .then((bytes) => context().decodeAudioData(bytes));
    buffer.catch(() => buffers.delete(name));
    buffers.set(name, buffer);
  }
  return buffer;
}

async function start(name: SoundName, loop: boolean, volume: number) {
  const ac = context();
  const buffer = await load(name);
  if (loop && !wantedLoops.has(name)) return;
  if (ac.state === 'suspended') await ac.resume();
  if (loop && !wantedLoops.has(name)) {
    if (playing.size === 0) void ac.suspend();
    return;
  }

  const source = ac.createBufferSource();
  source.buffer = buffer;
  source.loop = loop;
  const gain = ac.createGain();
  gain.gain.value = volume;
  source.connect(gain).connect(ac.destination);
  source.onended = () => {
    playing.delete(source);
    if (playing.size === 0 && wantedLoops.size === 0) void ac.suspend();
  };
  playing.add(source);
  if (loop) looping.set(name, source);
  source.start();
}

export function playSound(name: SoundName, opts: PlayOptions = {}) {
  const loop = opts.loop ?? false;
  if (loop) {
    if (wantedLoops.has(name)) return;
    wantedLoops.add(name);
  }

  start(name, loop, opts.volume ?? VOLUMES[name] ?? 1).catch((e) => {
    if (loop) wantedLoops.delete(name);
    log.warn(`Sound "${name}" failed to play`, e);
  });
}

export function stopSound(name: SoundName) {
  wantedLoops.delete(name);
  const source = looping.get(name);
  if (!source) return;
  looping.delete(name);
  source.stop();
}

export function stopAllSounds() {
  for (const name of [...wantedLoops]) stopSound(name);
}
