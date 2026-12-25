<script lang="ts">
  import type { Snippet } from 'svelte';
  import Avatar from '#lib/components/Avatar.svelte';
  import ListRow from '#lib/components/ListRow.svelte';
  import type { ContactResponse } from '#lib/types.js';

  let {
    contact,
    disabled = false,
    onclick,
    trailing,
  }: {
    contact: ContactResponse;
    disabled?: boolean;
    onclick: () => void;
    trailing?: Snippet;
  } = $props();
</script>

<ListRow title={contact.displayName} {disabled} {onclick} {trailing}>
  {#snippet leading()}
    <Avatar name={contact.displayName} src={contact.avatarPath} size={34} />
  {/snippet}
</ListRow>
