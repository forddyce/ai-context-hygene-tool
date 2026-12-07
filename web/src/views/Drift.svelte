<script lang="ts">
  import { fileHref } from '../lib/router.svelte'
  import type { DriftFinding, Report } from '../lib/types'

  let { report }: { report: Report } = $props()

  const ruleLabels: Record<string, string> = {
    'drift.dead_path': 'Dead path',
    'drift.dead_import': 'Dead import',
    'drift.stale_command': 'Stale command',
    'drift.stale_stack': 'Stale stack claim',
    'drift.duplicate_instructions': 'Duplicated instructions',
    'drift.always_loaded_budget': 'Always-loaded budget',
  }

  const byFile = $derived.by(() => {
    const groups = new Map<string, DriftFinding[]>()
    for (const d of report.drift) {
      const list = groups.get(d.path) ?? []
      list.push(d)
      groups.set(d.path, list)
    }
    return [...groups]
  })
</script>

<h1 class="title">Context drift</h1>
<p class="muted intro">
  Instruction files that no longer match the repo: paths that don't exist, commands that aren't
  defined, tools that aren't installed, duplicated instructions, and an oversized always-loaded budget.
</p>

{#if byFile.length === 0}
  <p class="card">No drift found. Instruction files match the repo.</p>
{:else}
  {#each byFile as [path, findings] (path)}
    <section class="card group">
      <h2><a class="mono" href={fileHref(path)}>{path}</a></h2>
      <ul>
        {#each findings as d, i (`${d.rule}-${d.line}-${i}`)}
          <li>
            {#if d.line}
              <a class="line mono" href={fileHref(d.path, d.line)} aria-label="Line {d.line}">L{d.line}</a>
            {:else}
              <span class="line mono muted">file</span>
            {/if}
            <span class="rule">{ruleLabels[d.rule] ?? d.rule}</span>
            <span class="message">{d.message}</span>
          </li>
        {/each}
      </ul>
    </section>
  {/each}
{/if}

<style>
  .title {
    font-size: 1.25rem;
  }

  .intro {
    max-inline-size: 70ch;
  }

  .group {
    margin-block-end: 0.75rem;
  }

  h2 {
    font-size: 1rem;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.4rem;
  }

  li {
    display: grid;
    grid-template-columns: 3.5rem 11rem 1fr;
    gap: 0.75rem;
    align-items: baseline;
    font-size: 0.9rem;
  }

  .rule {
    font-weight: 600;
  }

  @media (width < 40rem) {
    li {
      grid-template-columns: 3.5rem 1fr;
    }

    .message {
      grid-column: 2;
    }
  }
</style>
