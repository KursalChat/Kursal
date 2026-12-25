<script lang="ts">
  import { goto } from '$app/navigation';
  import { PhoneMissed, Pencil, Check, UserPlus } from '@lucide/svelte';
  import Avatar from '#lib/components/Avatar.svelte';
  import StatusDot from '#lib/components/StatusDot.svelte';
  import ListRow from '#lib/components/ListRow.svelte';
  import Badge from '#lib/components/Badge.svelte';
  import HomeHero from '#lib/components/home/HomeHero.svelte';
  import NodeTiles from '#lib/components/home/NodeTiles.svelte';
  import WhatsNew from '#lib/components/home/WhatsNew.svelte';
  import { contactsState } from '#lib/state/contacts.svelte.js';
  import { messagesState } from '#lib/state/messages.svelte.js';
  import { draftsState } from '#lib/state/drafts.svelte.js';
  import { viewport } from '#lib/state/viewport.svelte.js';
  import type { ContactResponse } from '#lib/types.js';
  import { t } from '#lib/i18n/index.js';

  interface AttentionRow {
    contact: ContactResponse;
    unread: number;
    unreadCapped: boolean;
    missedCall: boolean;
    hasDraft: boolean;
    ts: number;
  }

  const attention = $derived.by(() => {
    const rows: AttentionRow[] = [];
    for (const contact of contactsState.contacts) {
      const unread = messagesState.unreadFor(contact.userId);
      const msgs = messagesState.forContact(contact.userId);
      const last = msgs.length ? msgs[msgs.length - 1] : null;
      const missedCall =
        !!last?.callDetails &&
        last.direction === 'received' &&
        last.callDetails.outcome === 'missed';
      const hasDraft = !!draftsState.get(contact.userId);
      if (unread > 0 || missedCall || hasDraft) {
        rows.push({
          contact,
          unread,
          unreadCapped: messagesState.unreadCappedFor(contact.userId),
          missedCall,
          hasDraft,
          ts: last?.timestamp ?? contact.createdAt * 1000,
        });
      }
    }
    rows.sort((a, b) => (b.unread > 0 ? 1 : 0) - (a.unread > 0 ? 1 : 0) || b.ts - a.ts);
    return rows.slice(0, 8);
  });
</script>

<!-- On compact screens the conversation list is home, with this dashboard folded into its header. -->
{#if !viewport.compact}
  <div class="home" data-tauri-drag-region>
    <div class="home-inner">
      <HomeHero />
      <NodeTiles />

      <section class="attention" aria-label={t('home.attentionHeading')}>
        <h3>{t('home.attentionHeading')}</h3>
        {#if contactsState.loadFailed}
          <div class="caught-up">{t('layout.contactsLoadError')}</div>
        {:else if contactsState.contacts.length === 0}
          <button class="first-contact-cta" onclick={() => goto('/add-contact')}>
            <UserPlus size={15} />
            {t('layout.addFirstContact')}
          </button>
        {:else if attention.length === 0}
          <div class="caught-up">
            <span class="caught-up-icon"><Check size={15} /></span>
            {t('home.allCaughtUp')}
          </div>
        {:else}
          <div class="attention-list">
            {#each attention as row (row.contact.userId)}
              <ListRow
                title={row.contact.displayName}
                strong
                onclick={() => goto('/chat/' + row.contact.userId)}
              >
                {#snippet leading()}
                  <div class="attention-avatar">
                    <Avatar name={row.contact.displayName} src={row.contact.avatarPath} size={36} />
                    <StatusDot
                      status={contactsState.connectionStatus[row.contact.userId] ?? 'disconnected'}
                    />
                  </div>
                {/snippet}
                {#snippet trailing()}
                  <span class="chips">
                    {#if row.missedCall}
                      <span class="chip missed">
                        <PhoneMissed size={11} />
                        {t('home.missedCall')}
                      </span>
                    {/if}
                    {#if row.hasDraft}
                      <span class="chip draft">
                        <Pencil size={11} />
                        {t('home.draft')}
                      </span>
                    {/if}
                    {#if row.unread > 0}
                      <Badge count={row.unread} capped={row.unreadCapped} />
                    {/if}
                  </span>
                {/snippet}
              </ListRow>
            {/each}
          </div>
        {/if}
      </section>

      <WhatsNew />
    </div>
  </div>
{/if}

<style>
  .home {
    flex: 1;
    overflow-y: auto;
    scrollbar-gutter: stable both-edges;
    padding: 24px max(24px, var(--safe-right)) calc(24px + var(--safe-bottom))
      max(24px, var(--safe-left));
    display: flex;
    flex-direction: column;
  }

  @media (min-width: 769px) {
    .home {
      padding-top: calc(24px + var(--safe-top));
    }
  }
  .home-inner {
    width: 100%;
    max-width: 520px;
    margin: auto;
    display: flex;
    flex-direction: column;
    gap: 26px;
  }

  section {
    animation: rise 0.4s cubic-bezier(0.22, 1, 0.36, 1) both;
  }
  .attention {
    animation-delay: 60ms;
  }
  @media (prefers-reduced-motion: reduce) {
    section {
      animation: none;
    }
  }

  h3 {
    font-size: var(--text-2xs);
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--text-muted);
    margin-bottom: 8px;
  }

  .first-contact-cta {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 10px 18px;
    border-radius: var(--radius-md);
    background: var(--accent-solid);
    color: var(--on-accent);
    font-size: var(--text-sm);
    font-weight: 600;
    transition: background var(--transition);
  }
  @media (hover: hover) {
    .first-contact-cta:hover {
      background: var(--accent-solid-hover);
    }
  }

  .caught-up {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 14px;
    border: 1px dashed var(--border);
    border-radius: var(--radius-md);
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  .caught-up-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--accent-dim);
    color: var(--accent);
    flex-shrink: 0;
  }

  .attention-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .attention-avatar {
    position: relative;
    flex-shrink: 0;
  }
  .attention-avatar :global(.status-dot) {
    position: absolute;
    bottom: -1px;
    right: -1px;
    border: 2px solid var(--bg-secondary);
  }
  .chips {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: var(--text-2xs);
    font-weight: 600;
  }
  .chip.missed {
    background: var(--danger-dim);
    color: var(--danger);
  }
  .chip.draft {
    background: var(--bg-tertiary);
    color: var(--text-muted);
  }
</style>
