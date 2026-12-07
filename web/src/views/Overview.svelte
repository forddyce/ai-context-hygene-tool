<script lang="ts">
  import { approx, ago, bytes, kindLabels, percent, thousands } from '../lib/format'
  import { fileHref, href } from '../lib/router.svelte'
  import type { Report } from '../lib/types'

  let { report }: { report: Report } = $props()

  const t = $derived(report.totals)
  const alwaysLoaded = $derived(report.files.filter((f) => f.always_loaded))
  const topFiles = $derived([...report.files].sort((a, b) => b.tokens - a.tokens).slice(0, 10))
  const topDirs = $derived.by(() => {
    const dirs = new Map<string, { files: number; tokens: number }>()
    for (const f of report.files) {
      const slash = f.path.indexOf('/')
      const dir = slash === -1 ? '.' : f.path.slice(0, slash + 1)
      const d = dirs.get(dir) ?? { files: 0, tokens: 0 }
      d.files++
      d.tokens += f.tokens
      dirs.set(dir, d)
    }
    return [...dirs].sort((a, b) => b[1].tokens - a[1].tokens).slice(0, 10)
  })
  const maxKind = $derived(Math.max(1, ...report.by_kind.map((k) => k.tokens)))
</script>

<h1 class="visually-hidden">Overview</h1>

<section class="stats" aria-label="Summary">
  <div class="card stat">
    <span class="label">Total tokens</span>
    <span class="value">{approx(t.tokens)}</span>
    <span class="muted">{thousands(t.files)} files · {bytes(t.bytes)}</span>
  </div>
  <div class="card stat">
    <span class="label">Always-loaded</span>
    <span class="value">{approx(t.always_loaded_tokens)}</span>
    <span class="muted">{alwaysLoaded.length} {alwaysLoaded.length === 1 ? 'file' : 'files'} · paid every agent session</span>
  </div>
  <a class="card stat link safe" href={href('findings', { tier: 'safe' })}>
    <span class="label">Safe to clean</span>
    <span class="value">{thousands(report.tiers.safe_files)}</span>
    <span class="muted">{approx(report.tiers.safe_tokens)} tokens</span>
  </a>
  <a class="card stat link review" href={href('findings', { tier: 'review' })}>
    <span class="label">Review first</span>
    <span class="value">{thousands(report.tiers.review_files)}</span>
    <span class="muted">{approx(report.tiers.review_tokens)} tokens</span>
  </a>
  <a class="card stat link" href={href('drift')}>
    <span class="label">Context drift</span>
    <span class="value">{thousands(report.drift.length)}</span>
    <span class="muted">instruction-file findings</span>
  </a>
</section>

<p class="muted meta">
  {#if report.git}
    Git: {thousands(report.git.total_commits)} commits{#if report.git.head_commit_time}, last {ago(
        report.git.head_commit_time,
        report.generated_at,
      )}{/if}{#if report.git.history_truncated} (history truncated){/if}.
  {:else}
    Not a git repository: staleness and untracked checks are skipped.
  {/if}
  {#if t.skipped_binary + t.skipped_unreadable > 0}
    Skipped {thousands(t.skipped_binary)} binary and {thousands(t.skipped_unreadable)} unreadable files.
  {/if}
  Tokens estimated as {report.token_estimator}.
</p>

<div class="grid">
  <section class="card">
    <h2>Tokens by kind</h2>
    <ul class="bars">
      {#each report.by_kind as k (k.kind)}
        <li>
          <span class="bar-label">{kindLabels[k.kind]}</span>
          <span class="bar-track" aria-hidden="true">
            <span class="bar-fill" style:inline-size="{(k.tokens / maxKind) * 100}%"></span>
          </span>
          <span class="bar-value">{approx(k.tokens)} <span class="muted">{percent(k.tokens, t.tokens)}</span></span>
        </li>
      {/each}
    </ul>
  </section>

  <section class="card">
    <!-- Scrollable region: tabindex lets keyboard users scroll it. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="table-wrapper" tabindex="0" role="region" aria-labelledby="top-dirs-caption">
      <table>
        <caption id="top-dirs-caption">Top directories</caption>
        <thead>
          <tr><th scope="col">Directory</th><th scope="col" class="num">Files</th><th scope="col" class="num">Tokens</th></tr>
        </thead>
        <tbody>
          {#each topDirs as [dir, d] (dir)}
            <tr>
              <td class="path"><a href={href('treemap', { dir: dir === '.' ? '' : dir.slice(0, -1) })}>{dir}</a></td>
              <td class="num">{thousands(d.files)}</td>
              <td class="num">{approx(d.tokens)} <span class="muted">{percent(d.tokens, t.tokens)}</span></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>

  <section class="card wide">
    <!-- Scrollable region: tabindex lets keyboard users scroll it. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="table-wrapper" tabindex="0" role="region" aria-labelledby="top-files-caption">
      <table>
        <caption id="top-files-caption">Top 10 files by tokens</caption>
        <thead>
          <tr><th scope="col">File</th><th scope="col">Kind</th><th scope="col" class="num">Tokens</th></tr>
        </thead>
        <tbody>
          {#each topFiles as f (f.path)}
            <tr>
              <td class="path"><a href={fileHref(f.path)}>{f.path}</a></td>
              <td>{kindLabels[f.kind]}</td>
              <td class="num">{approx(f.tokens)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>

  {#if alwaysLoaded.length}
    <section class="card wide">
      <!-- Scrollable region: tabindex lets keyboard users scroll it. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="table-wrapper" tabindex="0" role="region" aria-labelledby="always-caption">
        <table>
          <caption id="always-caption">Always-loaded files</caption>
          <thead>
            <tr><th scope="col">File</th><th scope="col" class="num">Tokens</th></tr>
          </thead>
          <tbody>
            {#each alwaysLoaded as f (f.path)}
              <tr>
                <td class="path"><a href={fileHref(f.path)}>{f.path}</a></td>
                <td class="num">{approx(f.tokens)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
  {/if}
</div>

<style>
  .stats {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr));
    gap: 0.75rem;
  }

  .stat {
    display: grid;
    gap: 0.15rem;
    color: inherit;
    text-decoration: none;
  }

  .stat.link:hover {
    border-color: var(--accent);
  }

  .stat.safe {
    border-inline-start: 4px solid var(--safe-strong);
  }

  .stat.review {
    border-inline-start: 4px solid var(--review-strong);
  }

  .label {
    font-size: 0.8rem;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }

  .value {
    font-size: 1.6rem;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }

  .meta {
    font-size: 0.875rem;
    margin-block: 0.75rem 1.25rem;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 26rem), 1fr));
    gap: 0.75rem;
  }

  .wide {
    grid-column: 1 / -1;
  }

  .bars {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.45rem;
  }

  .bars li {
    display: grid;
    grid-template-columns: 9rem 1fr auto;
    gap: 0.75rem;
    align-items: center;
    font-size: 0.9rem;
  }

  .bar-track {
    block-size: 0.6rem;
    background: var(--surface-2);
    border-radius: 999px;
    overflow: hidden;
  }

  .bar-fill {
    display: block;
    block-size: 100%;
    background: var(--accent);
    border-radius: inherit;
    min-inline-size: 2px;
  }

  .bar-value {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  @media (forced-colors: active) {
    .bar-fill {
      background: CanvasText;
    }
  }
</style>
