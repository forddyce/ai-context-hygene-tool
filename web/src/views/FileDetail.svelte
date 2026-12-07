<script lang="ts">
  import { tick } from 'svelte'
  import Receipt from '../components/Receipt.svelte'
  import TierBadge from '../components/TierBadge.svelte'
  import { fetchFile } from '../lib/api'
  import { ago, approx, bytes, kindLabels, thousands } from '../lib/format'
  import { fileHref, href } from '../lib/router.svelte'
  import type { FilePreview, Report } from '../lib/types'

  let { report, path, line }: { report: Report; path: string; line: number | null } = $props()

  const file = $derived(report.files.find((f) => f.path === path))
  const drift = $derived(report.drift.filter((d) => d.path === path))
  const parentDir = $derived(path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '')

  let preview = $state<FilePreview | null>(null)
  let previewError = $state<string | null>(null)

  $effect(() => {
    const target = path
    preview = null
    previewError = null
    if (!file) return
    fetchFile(target)
      .then((p) => {
        if (target === path) preview = p
      })
      .catch((e: unknown) => {
        if (target === path) previewError = e instanceof Error ? e.message : String(e)
      })
  })

  // A trailing newline ends the last line; it doesn't start a new one.
  const lines = $derived(preview ? preview.content.replace(/\n$/, '').split('\n') : [])

  // Scroll the highlighted line into view once the preview has rendered.
  $effect(() => {
    if (!line || lines.length === 0) return
    tick().then(() => document.getElementById(`L${line}`)?.scrollIntoView({ block: 'center' }))
  })
</script>

{#if !file}
  <section class="card">
    <h1 class="title">File not found</h1>
    <p><code>{path}</code> is not in the current report. <a href={href('overview')}>Back to overview</a></p>
  </section>
{:else}
  <nav class="back" aria-label="Breadcrumb">
    <a href={href('treemap', { dir: parentDir })}>← {parentDir || 'root'}/</a>
  </nav>
  <header class="head">
    <h1 class="title mono">{file.path}</h1>
    {#if !file.protected}<TierBadge tier={file.tier} score={file.score} />{/if}
  </header>

  <div class="layout">
    <section class="card meta">
      <h2>Details</h2>
      <dl>
        <dt>Kind</dt>
        <dd>{kindLabels[file.kind]}</dd>
        <dt>Tokens</dt>
        <dd>{approx(file.tokens)}</dd>
        <dt>Size</dt>
        <dd>{bytes(file.bytes)}</dd>
        <dt>Always-loaded</dt>
        <dd>{file.always_loaded ? 'Yes, paid every agent session' : 'No'}</dd>
        {#if file.protected}
          <dt>Protected</dt>
          <dd>{file.protected}</dd>
        {/if}
        {#if file.git}
          <dt>Git</dt>
          <dd>
            {#if !file.git.tracked}
              Untracked
            {:else if file.git.last_commit_time}
              Last commit {ago(file.git.last_commit_time, report.generated_at)} · {thousands(file.git.commits_since ?? 0)}
              commits since
            {:else}
              Tracked, older than scanned history
            {/if}
          </dd>
        {/if}
        {#if file.modified_time}
          <dt>Modified</dt>
          <dd>{ago(file.modified_time, report.generated_at)}</dd>
        {/if}
      </dl>
    </section>

    <section class="card">
      <h2>Scoring receipt</h2>
      {#if file.receipt.length}
        <Receipt lines={file.receipt} />
      {:else}
        <p class="muted">No signals.</p>
      {/if}
      {#if drift.length}
        <h2 class="drift-title">Context drift</h2>
        <ul class="drift">
          {#each drift as d, i (`${d.rule}-${d.line}-${i}`)}
            <li>
              {#if d.line}<a class="mono" href={fileHref(d.path, d.line)}>L{d.line}</a>{/if}
              {d.message} <code class="muted">{d.rule}</code>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  </div>

  <section class="card preview-card">
    <h2>Preview</h2>
    {#if previewError}
      <p class="muted" role="alert">Could not load the file: {previewError}</p>
    {:else if !preview}
      <p class="muted" aria-live="polite">Loading…</p>
    {:else}
      {#if preview.truncated}<p class="muted">Showing the first 512 KB.</p>{/if}
      <!-- Scrollable region: tabindex lets keyboard users scroll it. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="code" tabindex="0" role="region" aria-label="File contents">
        <pre><code
            >{#each lines as text, i (i)}<span class="row" class:hl={line === i + 1} id="L{i + 1}"
                ><span class="ln" aria-hidden="true">{i + 1}</span>{text}
</span>{/each}</code
          ></pre>
      </div>
    {/if}
  </section>
{/if}

<style>
  .back {
    font-size: 0.875rem;
    margin-block-end: 0.5rem;
  }

  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 1rem;
    margin-block-end: 0.75rem;
  }

  .title {
    font-size: 1.15rem;
    margin: 0;
    word-break: break-all;
  }

  .layout {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 22rem), 1fr));
    gap: 0.75rem;
    margin-block-end: 0.75rem;
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.3rem 1rem;
    margin: 0;
    font-size: 0.9rem;
  }

  dt {
    color: var(--muted);
  }

  dd {
    margin: 0;
  }

  .drift-title {
    margin-block-start: 1rem;
  }

  .drift {
    padding-inline-start: 1.1rem;
    font-size: 0.9rem;
  }

  .code {
    overflow: auto;
    max-block-size: 70vh;
    background: var(--surface-2);
    border-radius: var(--radius);
  }

  pre {
    margin: 0;
    padding: 0.5rem 0;
    font-size: 0.8rem;
    line-height: 1.5;
  }

  .row {
    display: block;
    padding-inline-end: 1rem;
    white-space: pre;
  }

  .ln {
    display: inline-block;
    inline-size: 4.5ch;
    margin-inline-end: 1.5ch;
    text-align: end;
    color: var(--muted);
    user-select: none;
  }

  .hl {
    background: var(--review);
    box-shadow: inset 3px 0 0 var(--review-strong);
  }
</style>
