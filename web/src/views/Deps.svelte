<script lang="ts">
  import { fileHref } from '../lib/router.svelte'
  import type { DepFinding, Report } from '../lib/types'

  let { report }: { report: Report } = $props()

  const undeclared = $derived(report.deps.filter((d) => d.rule === 'deps.undeclared'))
  const unused = $derived(report.deps.filter((d) => d.rule === 'deps.unused'))
</script>

<h1 class="title">Dependencies</h1>
<p class="muted intro">
  Packages imported by code but never declared (a common hallucination symptom), and dependencies
  declared in a manifest that nothing imports. Local, relative, and standard-library imports are
  ignored; everything is checked offline against your own manifests.
</p>

{#if report.deps.length === 0}
  <p class="card">No dependency findings. Imports and manifests agree.</p>
{:else}
  {#if undeclared.length > 0}
    <section class="card group" aria-labelledby="undeclared-h">
      <h2 id="undeclared-h">Undeclared imports</h2>
      <ul>
        {#each undeclared as d (`u-${d.package}`)}
          <li>
            <code class="pkg mono">{d.package}</code>
            <span class="message">{d.message}</span>
            {#if d.imported_by.length > 0}
              <span class="files">
                {#each d.imported_by as f (f)}
                  <a class="mono" href={fileHref(f)}>{f}</a>
                {/each}
              </span>
            {/if}
          </li>
        {/each}
      </ul>
    </section>
  {/if}
  {#if unused.length > 0}
    <section class="card group" aria-labelledby="unused-h">
      <h2 id="unused-h">Declared but never imported</h2>
      <ul>
        {#each unused as d (`n-${d.manifest}-${d.package}`)}
          <li>
            <code class="pkg mono">{d.package}</code>
            <span class="message">{d.message}</span>
          </li>
        {/each}
      </ul>
      <p class="muted note">
        Advisory only: config-driven plugins, peer packages, and tools invoked via scripts may be
        listed even though they are in use.
      </p>
    </section>
  {/if}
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
    grid-template-columns: minmax(10rem, auto) 1fr;
    gap: 0.4rem 1rem;
    align-items: baseline;
    font-size: 0.9rem;
  }

  .pkg {
    font-weight: 600;
  }

  .files {
    grid-column: 2;
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
    font-size: 0.85rem;
  }

  .note {
    margin-block-start: 0.75rem;
    font-size: 0.85rem;
  }
</style>
