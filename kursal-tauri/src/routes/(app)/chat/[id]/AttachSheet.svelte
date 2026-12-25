<script lang="ts">
  import { Image, Camera, Paperclip } from '@lucide/svelte';
  import { t } from '#lib/i18n/index.js';
  import Sheet from '#lib/components/Sheet.svelte';
  import { OS } from '#lib/api/window.js';
  import type { PickerMode } from '#lib/utils/file-transfer-paths.js';

  interface Props {
    onClose: () => void;
    onPickFiles: (files: File[]) => void;
    onPickNative: (mode: PickerMode) => void;
  }

  let { onClose, onPickFiles, onPickNative }: Props = $props();
  const nativePickers = OS === 'ios';

  let galleryInput = $state<HTMLInputElement | null>(null);
  let filesInput = $state<HTMLInputElement | null>(null);
  let cameraInput = $state<HTMLInputElement | null>(null);

  function pickNative(mode: PickerMode) {
    onPickNative(mode);
    onClose();
  }

  function onFilesChange(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    input.value = '';
    if (files.length) onPickFiles(files);
    onClose();
  }
</script>

<Sheet
  mode="sheet"
  title={t('chat.attach.dialogAriaLabel')}
  {onClose}
  padding="22px max(10px, var(--safe-right)) 8px max(10px, var(--safe-left))"
  gap="0"
  z={300}
>
  <div class="sheet-actions">
    <button
      class="sheet-row"
      onclick={() => (nativePickers ? pickNative('media') : galleryInput?.click())}
    >
      <Image size={20} /><span>{t('chat.attach.photos')}</span>
    </button>
    <button class="sheet-row" onclick={() => cameraInput?.click()}>
      <Camera size={20} /><span>{t('chat.attach.camera')}</span>
    </button>
    <button
      class="sheet-row"
      onclick={() => (nativePickers ? pickNative('document') : filesInput?.click())}
    >
      <Paperclip size={20} /><span>{t('chat.attach.files')}</span>
    </button>
  </div>
  <input
    bind:this={galleryInput}
    class="hidden-input"
    type="file"
    accept="image/*,video/*"
    multiple
    onchange={onFilesChange}
  />
  <input
    bind:this={filesInput}
    class="hidden-input"
    type="file"
    multiple
    onchange={onFilesChange}
  />
  <input
    bind:this={cameraInput}
    class="hidden-input"
    type="file"
    accept="image/*"
    capture="environment"
    onchange={onFilesChange}
  />
</Sheet>

<style>
  .sheet-actions {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .sheet-row {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px 16px;
    color: var(--text-primary);
    border-radius: var(--radius-md);
    font-size: var(--text-md);
    text-align: left;
    transition: background var(--transition);
  }
  .sheet-row:active {
    background: var(--bg-hover);
  }
  @media (hover: hover) {
    .sheet-row:hover {
      background: var(--bg-hover);
    }
  }
  .hidden-input {
    position: absolute;
    width: 1px;
    height: 1px;
    opacity: 0;
    pointer-events: none;
  }
</style>
