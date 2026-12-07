<script lang="ts">
  import Receipt from '../components/Receipt.svelte'
  import TierBadge from '../components/TierBadge.svelte'
  import ActionDialog from '../components/ActionDialog.svelte'
  import { approx, kindLabels, thousands } from '../lib/format'
  import { fileHref, href } from '../lib/router.svelte'
  import { app } from '../lib/state.svelte'
  import type { ActionKind, ActionResult, FileKind, Report } from '../lib/types'

  let { report, params }: { report: Report; params: URLSearchParams } = $props()

  type TierFilter = 'flagged' | 'safe' | 'review' | 'all'

  const tier = $derived((params.get('tier') as TierFilter | null) ?? 'flagged')
  const kind = $derived((params.get('kind') as FileKind | null) ?? '')
  let query = $state('')

  const kinds = $derived([...new Set(report.files.map((f) => f.kind))].sort())

  const findings = $derived.by(() => {
    const q = query.trim().toLowerCase()
    return report.files
      .filter((f) => {
        if (tier === 'flagged' && f.tier === 'healthy') return false
        if (tier === 'safe' && f.tier !== 'safe') return false
        if (tier === 'review' && f.tier !== 'review') return false
        if (tier === 'all' && f.receipt.length === 0) return false
        if (kind && f.kind !== kind) return false
        return !q || f.path.toLowerCase().includes(q)
      })
      .sort((a, b) => b.score - a.score || b.tokens - a.tokens || a.path.localeCompare(b.path))
  })
  const shownTokens = $derived(findings.reduce((sum, f) => sum + f.tokens, 0))

  // --- selection + actions ---
  let selected = $state(new Set<string>())
  let dialog: ActionDialog
  let dialogAction = $state<ActionKind>('ignore')
  let dialogPaths = $state<string[]>([])

  // Drop selected paths that no longer exist after a rescan/action.
  $effect(() => {
    const live = new Set(report.files.map((f) => f.path))
    const next = new Set([...selected].filter((p) => live.has(p)))
    if (next.size !== selected.size) selected = next
  })

  function toggle(path: string, checked: boolean) {
    const next = new Set(selected)
    if (checked) next.add(path)
    else next.delete(path)
    selected = next
  }

  function openDialog(a: ActionKind) {
    dialogAction = a
    dialogPaths = [...selected].sort()
    dialog.open()
  }

  function applied(result: ActionResult) {
    app.report = result.report
    selected = new Set()
  }

  function go(next: { tier?: string; kind?: string }) {
    location.hash = href('findings', { tier: next.tier ?? tier, kind: next.kind ?? kind })
  }
</script>

<h1 class="title">Findings</h1>

<form class="filters" onsubmit={(e) => e.preventDefault()}>
  <label>
    Tier
    <select value={tier} onchange={(e) => go({ tier: e.currentTarget.value })}>
      <option value="flagged">Safe + Review</option>
      <option value="safe">Safe to clean</option>
      <option value="review">Review first</option>
      <option value="all">All files with signals</option>
    </select>
  </label>
  <label>
    Kind
    <select value={kind} onchange={(e) => go({ kind: e.currentTarget.value })}>
      <option value="">All kinds</option>
      {#each kinds as k (k)}
        <option value={k}>{kindLabels[k]}</option>
      {/each}
    </select>
  </label>
  <label class="search">
    Path contains
    <input type="search" bind:value={query} placeholder="e.g. docs/" />
  </label>
</form>

<p class="muted summary" aria-live="polite">
  {thousands(findings.length)} files · {approx(shownTokens)} tokens
</p>

{#if findings.length === 0}
  <p class="card">No files match these filters.</p>
{:else}
  <ol class="list">
    {#each findings as f, i (f.path)}
      <li class="card finding" class:deferred={i >= 12}>
        <div class="head">
          {#if f.protected}
            <span
              class="pick disabled"
              title="Protected: {f.protected}"
              aria-label="{f.path} is protected and cannot be selected">—</span
            >
          {:else}
            <input
              class="pick"
              type="checkbox"
              checked={selected.has(f.path)}
              onchange={(e) => toggle(f.path, e.currentTarget.checked)}
              aria-label="Select {f.path}"
            />
          {/if}
          <a class="path mono" href={fileHref(f.path)}>{f.path}</a>
          <span class="muted">{approx(f.tokens)} tokens · {kindLabels[f.kind]}</span>
          <TierBadge tier={f.tier} score={f.score} />
        </div>
        <Receipt lines={f.receipt} />
      </li>
    {/each}
  </ol>
{/if}

{#if selected.size > 0}
  <div class="action-bar" role="region" aria-label="Actions for selected files">
    <span>{selected.size} selected</span>
    <button type="button" onclick={() => openDialog('ignore')}>Hide from agents</button>
    <button type="button" onclick={() => openDialog('archive')}>Archive</button>
    <button type="button" class="danger" onclick={() => openDialog('trash')}>Trash</button>
    <button type="button" class="clear" onclick={() => (selected = new Set())}>Clear</button>
  </div>
{/if}

<ActionDialog
  bind:this={dialog}
  action={dialogAction}
  paths={dialogPaths}
  onapplied={applied}
  onclose={() => {}}
/>

<style>
  .title {
    font-size: 1.25rem;
  }

  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem 1.25rem;
    align-items: end;
  }

  label {
    display: grid;
    gap: 0.2rem;
    font-size: 0.85rem;
    color: var(--muted);
  }

  select,
  input {
    padding: 0.35rem 0.5rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
  }

  .search {
    flex: 1 1 14rem;
  }

  .summary {
    font-size: 0.875rem;
  }

  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.6rem;
  }

  .finding {
    display: grid;
    gap: 0.6rem;
  }

  /* Cards past the first screenful skip rendering work until scrolled near. */
  .deferred {
    content-visibility: auto;
    contain-intrinsic-size: auto none auto 120px;
  }

  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.25rem 0.75rem;
  }

  .path {
    font-weight: 600;
    word-break: break-all;
  }

  .head :global(.badge) {
    margin-inline-start: auto;
  }

  .pick {
    align-self: center;
    inline-size: 1rem;
    block-size: 1rem;
    accent-color: var(--accent);
  }

  .pick.disabled {
    color: var(--muted);
    text-align: center;
  }

  .action-bar {
    position: sticky;
    inset-block-end: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin-block-start: 1rem;
    padding: 0.6rem 1rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  .action-bar span {
    font-size: 0.875rem;
    margin-inline-end: 0.5rem;
  }

  .action-bar button {
    padding: 0.35rem 0.8rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .action-bar .danger {
    border-color: var(--safe-strong);
    color: var(--safe-strong);
  }

  .action-bar .clear {
    margin-inline-start: auto;
  }
</style>
