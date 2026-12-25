import { untrack } from 'svelte';
import { messagesState } from '#lib/state/messages.svelte.js';
import type { ChatData } from './chatData.svelte';

export interface AudioTrack {
  id: string;
  src: string;
  name: string;
}

// One player for the whole chat. It lives outside the bubbles, which are
// unmounted once they are scrolled far enough away.
export class ChatAudio {
  track = $state.raw<AudioTrack | null>(null);
  paused = $state(true);
  currentTime = $state(0);
  duration = $state(0);
  // Whether the track's own bubble is on screen; the pill stands in when it isn't.
  inView = $state(false);

  // Recorded webm/opus files can report an Infinity duration until fully read.
  known = $derived(Number.isFinite(this.duration) && this.duration > 0);

  #el = new Audio();

  constructor(data: ChatData) {
    const el = this.#el;
    let frame = 0;
    const follow = () => {
      cancelAnimationFrame(frame);
      this.currentTime = el.currentTime;
      if (!el.paused) frame = requestAnimationFrame(follow);
    };
    el.addEventListener('play', () => {
      this.paused = false;
      follow();
    });
    el.addEventListener('pause', () => (this.paused = true));
    el.addEventListener('timeupdate', () => (this.currentTime = el.currentTime));
    el.addEventListener('durationchange', () => (this.duration = el.duration));
    el.addEventListener('ended', this.stop);
    el.addEventListener('error', this.stop);

    $effect(() => {
      void data.contactId;
      return this.stop;
    });

    $effect(() => {
      const id = this.track?.id;
      if (id && messagesState.isDeleted(data.contactId, id)) untrack(this.stop);
    });
  }

  #select(track: AudioTrack) {
    if (this.track?.id === track.id) return;
    this.#el.pause();
    this.#el.src = track.src;
    this.track = track;
    this.currentTime = 0;
    this.duration = 0;
    this.inView = true;
  }

  toggle = (track: AudioTrack) => {
    this.#select(track);
    if (this.#el.paused) void this.#el.play().catch(() => {});
    else this.#el.pause();
  };

  seek = (track: AudioTrack, time: number) => {
    this.#select(track);
    this.#el.currentTime = time;
    this.currentTime = time;
  };

  stop = () => {
    this.#el.pause();
    this.#el.removeAttribute('src');
    this.#el.load();
    this.track = null;
    this.paused = true;
    this.currentTime = 0;
    this.duration = 0;
  };
}
