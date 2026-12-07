<script lang="ts">
  import Receipt from '../components/Receipt.svelte'
  import TierBadge from '../components/TierBadge.svelte'
  import { approx, kindLabels, thousands } from '../lib/format'
  import { fileHref, href } from '../lib/router.svelte'
  import type { FileKind, Report } from '../lib/types'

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
          <a class="path mono" href={fileHref(f.path)}>{f.path}</a>
          <span class="muted">{approx(f.tokens)} tokens · {kindLabels[f.kind]}</span>
          <TierBadge tier={f.tier} score={f.score} />
        </div>
        <Receipt lines={f.receipt} />
      </li>
    {/each}
  </ol>
{/if}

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
</style>
