<script lang="ts">
  import { onMount } from 'svelte'
  import { fetchManifest, restore } from '../lib/api'
  import { app } from '../lib/state.svelte'
  import { ago, thousands } from '../lib/format'
  import { fileHref } from '../lib/router.svelte'
  import type { Manifest, RestoreOutcome } from '../lib/types'

  let manifest = $state<Manifest | null>(null)
  let error = $state<string | null>(null)
  let restoring = $state<string | null>(null)
  let lastOutcome = $state<RestoreOutcome | null>(null)

  const actionLabels: Record<string, string> = {
    ignore: 'Ignore',
    archive: 'Archive',
    trash: 'Trash',
  }

  async function load() {
    error = null
    try {
      manifest = await fetchManifest()
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    }
  }

  async function undo(id: string) {
    restoring = id
    error = null
    try {
      const r = await restore(id)
      lastOutcome = r.outcome
      app.report = r.report
      await load()
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      restoring = null
    }
  }

  onMount(load)
</script>

<h1 class="title">History</h1>
<p class="muted">
  Actions are recorded in <code>.ctx-clean/manifest.json</code>. Everything here can be undone —
  restore also works with <code>ctx-clean restore</code> in the terminal.
</p>

{#if error}
  <p class="card notice" role="alert">{error}</p>
{/if}

{#if lastOutcome}
  <section class="card outcome" aria-live="polite">
    {#each lastOutcome.restored as r (r)}
      <p>{r}</p>
    {/each}
    {#each lastOutcome.warnings as w (w)}
      <p class="warn">{w}</p>
    {/each}
  </section>
{/if}

{#if !manifest}
  <p class="muted">Loading…</p>
{:else if manifest.entries.length === 0}
  <p class="card">No actions recorded yet.</p>
{:else}
  <ol class="list">
    {#each [...manifest.entries].reverse() as e (e.id)}
      <li class="card entry" class:undone={e.undone}>
        <div class="head">
          <strong>{actionLabels[e.action] ?? e.action}</strong>
          <span class="muted">
            {ago(e.time, Date.now() / 1000)} · {thousands(e.items.length)} path{e.items.length === 1
              ? ''
              : 's'}
          </span>
          <code class="id">{e.id}</code>
          {#if e.undone}
            <span class="badge-undone">undone</span>
          {:else}
            <button
              type="button"
              onclick={() => undo(e.id)}
              disabled={restoring !== null}
            >
              {restoring === e.id ? 'Restoring…' : 'Restore'}
            </button>
          {/if}
        </div>
        <ul class="paths">
          {#each e.items as item (item.path + item.agent)}
            <li>
              <a class="mono" href={fileHref(item.path)}>{item.path}</a>
              {#if item.agent}<span class="muted">via {item.agent}</span>{/if}
            </li>
          {/each}
        </ul>
      </li>
    {/each}
  </ol>
{/if}

<style>
  .title {
    font-size: 1.25rem;
  }

  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.6rem;
  }

  .entry {
    display: grid;
    gap: 0.5rem;
  }

  .entry.undone {
    opacity: 0.6;
  }

  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.25rem 0.75rem;
  }

  .head button {
    margin-inline-start: auto;
    padding: 0.3rem 0.8rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  .id {
    font-size: 0.75rem;
    color: var(--muted);
  }

  .badge-undone {
    margin-inline-start: auto;
    font-size: 0.75rem;
    color: var(--muted);
  }

  .paths {
    list-style: none;
    margin: 0;
    padding: 0;
    font-size: 0.85rem;
    display: grid;
    gap: 0.15rem;
  }

  .warn {
    color: var(--review-strong);
  }

  .outcome {
    border-color: var(--accent);
    margin-block-end: 1rem;
  }

  .notice {
    border-color: var(--safe-strong);
  }
</style>
