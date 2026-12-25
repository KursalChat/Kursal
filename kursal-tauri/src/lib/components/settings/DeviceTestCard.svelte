<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { Mic, Square, Video } from '@lucide/svelte';
  import Button from '#lib/components/Button.svelte';
  import SettingCard from './SettingCard.svelte';
  import SettingRow from './SettingRow.svelte';
  import Select from './Select.svelte';
  import { deviceTestState as test } from '#lib/state/deviceTest.svelte.js';
  import { callState } from '#lib/state/call.svelte.js';
  import { prefsState } from '#lib/state/prefs.svelte.js';
  import { drawFrame } from '#lib/call/video.js';
  import { cameraName } from '#lib/call/cameraName.js';
  import { t } from '#lib/i18n/index.js';

  let canvas = $state<HTMLCanvasElement | null>(null);

  const inCall = $derived(callState.status !== 'idle');
  const audioBusy = $derived(test.audioStatus !== 'idle');
  const cameraBusy = $derived(test.cameraActive || test.cameraStarting);
  const mirrored = $derived(prefsState.mirrorSelfView && test.facing !== 'environment');

  const audioHint = $derived.by(() => {
    if (inCall) return t('settings.calls.testInCall');
    if (test.audioStatus === 'recording') return t('settings.calls.testRecording');
    if (test.audioStatus === 'playing') return t('settings.calls.testPlaying');
    return t('settings.calls.testAudioHint');
  });

  const cameraHint = $derived.by(() => {
    if (!test.cameraSupported) return t('chat.call.videoUnsupported');
    if (inCall) return t('settings.calls.testInCall');
    return t('settings.calls.testCameraHint');
  });

  const cameraOptions = $derived(
    test.cameras.map((cam) => ({ value: cam.id, label: cameraName(cam) }))
  );

  onMount(() => {
    void test.refreshCameras();
    return () => void test.stopAll();
  });

  $effect(() => {
    if (inCall) untrack(() => void test.stopAll());
  });

  $effect(() => {
    const el = canvas;
    if (!el) return;
    const ctx = el.getContext('2d');
    test.setFrameSink((frame, rotation) => {
      drawFrame(el, ctx, frame, rotation);
      frame.close();
    });
    return () => test.setFrameSink(null);
  });
</script>

<SettingCard title={t('settings.calls.testCard')} description={t('settings.calls.testDescription')}>
  <SettingRow title={t('settings.calls.testAudioRow')} description={audioHint} disabled={inCall}>
    <div class="audio-ctl">
      {#if audioBusy}
        <div
          class="meter"
          role="meter"
          aria-label={t('settings.calls.testLevel')}
          aria-valuemin={0}
          aria-valuemax={1}
          aria-valuenow={test.audioLevel}
        >
          <span
            class={['meter-fill', { playing: test.audioStatus === 'playing' }]}
            style:transform="scaleX({test.audioLevel})"
          ></span>
        </div>
        <Button variant="secondary" onclick={() => void test.stopAudio()}>
          <Square size={13} />
          {t('settings.calls.testStop')}
        </Button>
      {:else}
        <Button variant="secondary" disabled={inCall} onclick={() => void test.startAudio()}>
          <Mic size={13} />
          {t('settings.calls.testAudioStart')}
        </Button>
      {/if}
    </div>
  </SettingRow>

  <SettingRow
    title={t('settings.calls.testCameraRow')}
    description={cameraHint}
    disabled={inCall || !test.cameraSupported}
  >
    {#if cameraBusy}
      <Button
        variant="secondary"
        loading={test.cameraStarting}
        onclick={() => void test.stopCamera()}
      >
        <Square size={13} />
        {t('settings.calls.testStop')}
      </Button>
    {:else}
      <Button
        variant="secondary"
        disabled={inCall || !test.cameraSupported}
        onclick={() => void test.startCamera()}
      >
        <Video size={13} />
        {t('settings.calls.testCameraStart')}
      </Button>
    {/if}
  </SettingRow>

  {#if test.cameraActive}
    <div class="preview-wrap">
      <canvas class={['preview', { mirrored }]} bind:this={canvas}></canvas>
      {#if test.cameras.length > 1}
        <Select
          ariaLabel={t('settings.calls.testCameraRow')}
          value={test.cameraId ?? ''}
          options={cameraOptions}
          onchange={(id) => void test.selectCamera(id)}
          minWidth="200px"
        />
      {/if}
    </div>
  {/if}
</SettingCard>

<style>
  .audio-ctl {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .meter {
    position: relative;
    width: 96px;
    height: 6px;
    overflow: hidden;
    border-radius: 999px;
    background: var(--bg-hover);
  }
  .meter-fill {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: var(--success);
    transform-origin: left center;
    transition: transform 0.08s linear;
  }
  .meter-fill.playing {
    background: var(--accent);
  }
  .preview-wrap {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 4px 14px 14px;
  }
  .preview {
    display: block;
    max-width: 100%;
    max-height: 280px;
    border-radius: var(--radius-md);
    background: var(--media-bg);
  }
  .mirrored {
    transform: scaleX(-1);
  }
  @media (prefers-reduced-motion: reduce) {
    .meter-fill {
      transition: none;
    }
  }
</style>
