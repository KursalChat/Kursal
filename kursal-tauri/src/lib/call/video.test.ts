import { beforeEach, describe, expect, it, vi } from 'vitest';
import { VideoReceiver } from './video';

class FakeDecoder {
  static all: FakeDecoder[] = [];
  state = 'unconfigured';
  decode = vi.fn();
  constructor(readonly callbacks: { output: (frame: unknown) => void; error: () => void }) {
    FakeDecoder.all.push(this);
  }
  configure() {
    this.state = 'configured';
  }
  close() {
    this.state = 'closed';
  }
  fail() {
    this.state = 'closed';
    this.callbacks.error();
  }
}

function chunk(key: boolean): ArrayBuffer {
  const bytes = new ArrayBuffer(12);
  new DataView(bytes).setUint8(1, key ? 1 : 0);
  return bytes;
}

function setup() {
  const receiver = new VideoReceiver();
  receiver.onFrame = vi.fn();
  receiver.onNeedsKeyframe = vi.fn();
  receiver.onFatal = vi.fn();
  receiver.configure('avc1.42001f', 640, 480);
  return receiver;
}

const latest = () => FakeDecoder.all[FakeDecoder.all.length - 1];

beforeEach(() => {
  FakeDecoder.all = [];
  vi.stubGlobal('VideoDecoder', FakeDecoder);
  vi.stubGlobal('EncodedVideoChunk', class {});
});

describe('VideoReceiver', () => {
  it('goes on with a new decoder, from a keyframe, after an error', () => {
    const receiver = setup();
    latest().callbacks.output({});
    latest().fail();

    expect(FakeDecoder.all).toHaveLength(2);
    expect(receiver.onNeedsKeyframe).toHaveBeenCalledOnce();
    receiver.push(chunk(false));
    expect(latest().decode).not.toHaveBeenCalled();
    receiver.push(chunk(true));
    expect(latest().decode).toHaveBeenCalledOnce();
    expect(receiver.onFatal).not.toHaveBeenCalled();
  });

  it('gives up on a stream it never decoded, or that keeps failing', () => {
    const unsupported = setup();
    latest().fail();
    expect(unsupported.onFatal).toHaveBeenCalledOnce();

    const broken = setup();
    latest().callbacks.output({});
    for (let i = 0; i < 4; i++) latest().fail();
    expect(broken.onFatal).toHaveBeenCalledOnce();
  });
});
