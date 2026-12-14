<script lang="ts">
  import { onMount } from 'svelte'
  import { app, load, rescan } from './lib/state.svelte'
  import { href, route, type View } from './lib/router.svelte'
  import Overview from './views/Overview.svelte'
  import Treemap from './views/Treemap.svelte'
  import Findings from './views/Findings.svelte'
  import Drift from './views/Drift.svelte'
  import Deps from './views/Deps.svelte'
  import FileDetail from './views/FileDetail.svelte'
  import History from './views/History.svelte'

  const nav: { view: View; label: string }[] = [
    { view: 'overview', label: 'Overview' },
    { view: 'treemap', label: 'Treemap' },
    { view: 'findings', label: 'Findings' },
    { view: 'drift', label: 'Drift' },
    { view: 'deps', label: 'Deps' },
    { view: 'history', label: 'History' },
  ]

  onMount(load)

  const counts = $derived(
    app.report
      ? {
          findings: app.report.tiers.safe_files + app.report.tiers.review_files,
          drift: app.report.drift.length,
          deps: app.report.deps.length,
        }
      : null,
  )
</script>

<header class="site-header">
  <div class="header-inner">
    <a class="brand" href={href('overview')}>ctx-clean</a>
    {#if app.report}
      <span class="root mono" title={app.report.root}>{app.report.root}</span>
    {/if}
    <nav aria-label="Primary">
      <ul>
        {#each nav as item (item.view)}
          <li>
            <a href={href(item.view)} aria-current={route.view === item.view ? 'page' : undefined}>
              {item.label}
              {#if item.view === 'findings' && counts}<span class="count">{counts.findings}</span>{/if}
              {#if item.view === 'drift' && counts}<span class="count">{counts.drift}</span>{/if}
              {#if item.view === 'deps' && counts}<span class="count">{counts.deps}</span>{/if}
            </a>
          </li>
        {/each}
      </ul>
    </nav>
    <button class="rescan" type="button" onclick={rescan} disabled={app.rescanning || !app.report}>
      {app.rescanning ? 'Rescanning…' : 'Rescan'}
    </button>
  </div>
</header>

<main>
  {#if app.unauthorized}
    <section class="card notice" role="alert">
      <h1>Session required</h1>
      <p>
        Open the link printed in the terminal where you ran <code>ctx-clean ui</code>. It contains a
        one-time token that unlocks this session.
      </p>
    </section>
  {:else if app.error && !app.report}
    <section class="card notice" role="alert">
      <h1>Could not load the report</h1>
      <p class="mono">{app.error}</p>
      <button type="button" onclick={load}>Retry</button>
    </section>
  {:else if app.loading && !app.report}
    <p class="muted" aria-live="polite">Loading report…</p>
  {:else if app.report}
    {#if app.error}
      <p class="card notice" role="alert">Rescan failed: <span class="mono">{app.error}</span></p>
    {/if}
    {#if route.view === 'treemap'}
      <Treemap report={app.report} dir={route.params.get('dir') ?? ''} />
    {:else if route.view === 'findings'}
      <Findings report={app.report} params={route.params} />
    {:else if route.view === 'drift'}
      <Drift report={app.report} />
    {:else if route.view === 'deps'}
      <Deps report={app.report} />
    {:else if route.view === 'history'}
      <History />
    {:else if route.view === 'file'}
      <FileDetail
        report={app.report}
        path={route.params.get('path') ?? ''}
        line={Number(route.params.get('line')) || null}
      />
    {:else}
      <Overview report={app.report} />
    {/if}
  {/if}
</main>

<style>
  .site-header {
    background: var(--surface);
    border-block-end: 1px solid var(--border);
    position: sticky;
    inset-block-start: 0;
    z-index: 10;
  }

  .header-inner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 1rem;
    max-inline-size: 80rem;
    margin-inline: auto;
    padding: 0.6rem 1.25rem;
  }

  .brand {
    font-weight: 700;
    color: var(--text);
    text-decoration: none;
  }

  .root {
    color: var(--muted);
    font-size: 0.8rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-inline-size: 28ch;
  }

  nav {
    margin-inline-start: auto;
  }

  nav ul {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    list-style: none;
    margin: 0;
    padding: 0;
  }

  nav a {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.35rem 0.7rem;
    border-radius: 999px;
    color: var(--text);
    text-decoration: none;
  }

  nav a:hover {
    background: var(--surface-2);
  }

  /* Current page: background plus a bold label, not color alone. */
  nav a[aria-current='page'] {
    background: var(--surface-2);
    font-weight: 600;
    box-shadow: inset 0 -2px 0 var(--accent);
  }

  .count {
    font-size: 0.75rem;
    padding: 0 0.45rem;
    border-radius: 999px;
    background: var(--border);
    font-variant-numeric: tabular-nums;
  }

  .rescan {
    padding: 0.35rem 0.9rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  .rescan:disabled {
    cursor: progress;
    opacity: 0.7;
  }

  main {
    max-inline-size: 80rem;
    margin-inline: auto;
    padding: 1.25rem;
  }

  .notice {
    margin-block-end: 1rem;
    border-color: var(--review-strong);
  }

  @media (forced-colors: active) {
    nav a[aria-current='page'] {
      outline: 2px solid CanvasText;
    }
  }
</style>
