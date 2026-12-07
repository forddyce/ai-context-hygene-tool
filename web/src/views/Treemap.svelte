<script lang="ts">
  import { hierarchy, treemap, type HierarchyRectangularNode } from 'd3-hierarchy'
  import { approx, kindLabels, percent, tierLabels } from '../lib/format'
  import { fileHref, href } from '../lib/router.svelte'
  import type { FileRecord, Report } from '../lib/types'

  let { report, dir }: { report: Report; dir: string } = $props()

  interface TNode {
    name: string
    path: string
    children?: TNode[]
    file?: FileRecord
  }

  /** Directory tree built from the flat file list. */
  const tree = $derived.by(() => {
    const root: TNode = { name: '.', path: '', children: [] }
    const dirs = new Map<string, TNode>([['', root]])
    for (const file of report.files) {
      const parts = file.path.split('/')
      let parent = root
      for (let i = 0; i < parts.length - 1; i++) {
        const path = parts.slice(0, i + 1).join('/')
        let node = dirs.get(path)
        if (!node) {
          node = { name: parts[i], path, children: [] }
          dirs.set(path, node)
          parent.children!.push(node)
        }
        parent = node
      }
      parent.children!.push({ name: parts.at(-1)!, path: file.path, file })
    }
    return { root, dirs }
  })

  const current = $derived(tree.dirs.get(dir) ?? tree.root)
  const crumbs = $derived.by(() => {
    const parts = current.path ? current.path.split('/') : []
    return parts.map((name, i) => ({ name, path: parts.slice(0, i + 1).join('/') }))
  })

  let width = $state(0)
  let height = $state(0)

  type Rect = HierarchyRectangularNode<TNode>

  const layout = $derived.by(() => {
    if (width < 10 || height < 10) return null
    const h = hierarchy(current)
      .sum((d) => (d.file ? Math.max(d.file.tokens, 1) : 0))
      .sort((a, b) => (b.value ?? 0) - (a.value ?? 0))
    return treemap<TNode>()
      .size([width, height])
      .paddingInner(2)
      .paddingOuter((n) => (n.depth === 0 ? 0 : 3))
      .paddingTop((n) => (n.depth === 1 && n.children ? 20 : n.depth === 0 ? 0 : 3))
      .round(true)(h)
  })

  /** Render two levels: folders as framed groups, and their direct children as tiles. */
  const nodes = $derived(layout ? layout.descendants().filter((n) => n.depth >= 1 && n.depth <= 2) : [])
  const total = $derived(layout?.value ?? 0)

  /** Share of a folder's tokens that sit in flagged (Safe/Review) files. */
  function flaggedShare(n: Rect): number {
    let flagged = 0
    for (const leaf of n.leaves()) {
      if (leaf.data.file && leaf.data.file.tier !== 'healthy') flagged += leaf.data.file.tokens
    }
    return (n.value ?? 0) === 0 ? 0 : flagged / (n.value ?? 1)
  }

  function fileClass(f: FileRecord): string {
    if (f.protected) return 'protected'
    if (f.tier !== 'healthy') return f.tier
    return f.score > 0 ? 'signals' : 'clean'
  }

  function label(n: Rect): string {
    const f = n.data.file
    const tokens = `${approx(n.value ?? 0)} tokens (${percent(n.value ?? 0, total)})`
    if (!f) return `Folder ${n.data.path}/: ${tokens}`
    const status = f.protected ? `protected (${f.protected})` : `${tierLabels[f.tier]}, score ${f.score}`
    return `${f.path}: ${tokens}, ${kindLabels[f.kind]}, ${status}`
  }
</script>

<div class="toolbar">
  <h1 class="title">Treemap</h1>
  <nav aria-label="Folder path" class="crumbs">
    <ol>
      <li><a href={href('treemap')} aria-current={crumbs.length === 0 ? 'page' : undefined}>{report.root.split('/').at(-1)}</a></li>
      {#each crumbs as c, i (c.path)}
        <li>
          <a href={href('treemap', { dir: c.path })} aria-current={i === crumbs.length - 1 ? 'page' : undefined}>{c.name}</a>
        </li>
      {/each}
    </ol>
  </nav>
  <span class="muted total">{approx(total)} tokens</span>
</div>

{#if dir && !tree.dirs.has(dir)}
  <p class="card" role="status">Folder <code>{dir}</code> is not in the current report; showing the root.</p>
{/if}

<ul class="legend" aria-label="Legend">
  <li><span class="swatch safe"></span>Safe to clean</li>
  <li><span class="swatch review"></span>Review first</li>
  <li><span class="swatch signals"></span>Healthy, some signals</li>
  <li><span class="swatch clean"></span>Healthy</li>
  <li><span class="swatch protected"></span>Protected</li>
</ul>

<p class="muted hint">Tile area is proportional to estimated tokens. Select a folder to zoom in, or a file to see its receipt.</p>

<div class="treemap" bind:clientWidth={width} bind:clientHeight={height}>
  {#each nodes as n (n.data.path)}
    {@const w = n.x1 - n.x0}
    {@const h = n.y1 - n.y0}
    {#if n.data.file}
      <a
        class="tile {fileClass(n.data.file)}"
        href={fileHref(n.data.path)}
        style:inset-inline-start="{n.x0}px"
        style:inset-block-start="{n.y0}px"
        style:inline-size="{w}px"
        style:block-size="{h}px"
        title={label(n)}
        aria-label={label(n)}
      >
        {#if w > 56 && h > 22}<span class="name">{n.data.name}</span>{/if}
        {#if w > 56 && h > 40}<span class="tokens">{approx(n.value ?? 0)}</span>{/if}
      </a>
    {:else if n.depth === 1}
      <a
        class="folder"
        href={href('treemap', { dir: n.data.path })}
        style:inset-inline-start="{n.x0}px"
        style:inset-block-start="{n.y0}px"
        style:inline-size="{w}px"
        style:block-size="{h}px"
        style:--flagged="{Math.round(flaggedShare(n) * 100)}%"
        title={label(n)}
        aria-label={label(n)}
      >
        {#if w > 40}<span class="folder-name">{n.data.name}/ <span class="tokens">{approx(n.value ?? 0)}</span></span>{/if}
      </a>
    {:else}
      <a
        class="tile subfolder"
        href={href('treemap', { dir: n.data.path })}
        style:inset-inline-start="{n.x0}px"
        style:inset-block-start="{n.y0}px"
        style:inline-size="{w}px"
        style:block-size="{h}px"
        style:--flagged="{Math.round(flaggedShare(n) * 100)}%"
        title={label(n)}
        aria-label={label(n)}
      >
        {#if w > 56 && h > 22}<span class="name">{n.data.name}/</span>{/if}
        {#if w > 56 && h > 40}<span class="tokens">{approx(n.value ?? 0)}</span>{/if}
      </a>
    {/if}
  {/each}
</div>

<style>
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.5rem 1rem;
    margin-block-end: 0.5rem;
  }

  .title {
    font-size: 1.25rem;
    margin: 0;
  }

  .crumbs ol {
    display: flex;
    flex-wrap: wrap;
    list-style: none;
    margin: 0;
    padding: 0;
    font-family: var(--mono);
    font-size: 0.9rem;
  }

  .crumbs li + li::before {
    content: '/';
    padding-inline: 0.35rem;
    color: var(--muted);
  }

  .crumbs a[aria-current='page'] {
    color: var(--text);
    font-weight: 600;
    text-decoration: none;
  }

  .total {
    margin-inline-start: auto;
    font-variant-numeric: tabular-nums;
  }

  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem 1rem;
    list-style: none;
    margin: 0 0 0.25rem;
    padding: 0;
    font-size: 0.85rem;
  }

  .legend li {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
  }

  .swatch {
    inline-size: 0.9rem;
    block-size: 0.9rem;
    border-radius: 3px;
    border: 1px solid var(--border);
  }

  .hint {
    font-size: 0.85rem;
    margin-block: 0 0.5rem;
  }

  .treemap {
    position: relative;
    block-size: min(72vh, 760px);
    min-block-size: 320px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }

  .tile,
  .folder {
    position: absolute;
    overflow: hidden;
    color: var(--text);
    text-decoration: none;
    border-radius: 3px;
  }

  .tile {
    display: flex;
    flex-direction: column;
    padding: 0.2rem 0.35rem;
    font-size: 0.75rem;
    line-height: 1.25;
    border: 1px solid color-mix(in srgb, var(--text) 12%, transparent);
  }

  .tile:hover,
  .folder:hover {
    filter: brightness(0.95);
    z-index: 2;
  }

  .tile:focus-visible,
  .folder:focus-visible {
    z-index: 3;
    outline-offset: -2px;
  }

  .folder {
    background: color-mix(in srgb, var(--surface-2) 70%, transparent);
    border: 1px solid var(--border);
  }

  .folder-name {
    display: block;
    padding: 0.1rem 0.35rem;
    font-size: 0.75rem;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .name {
    font-family: var(--mono);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .tokens {
    color: var(--muted);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }

  .safe {
    background: var(--safe);
    border-color: var(--safe-strong);
  }

  .review {
    background: var(--review);
    border-color: var(--review-strong);
  }

  .signals {
    background: var(--healthy);
  }

  .clean {
    background: var(--neutral);
  }

  .protected {
    background: repeating-linear-gradient(
      45deg,
      var(--protected) 0 6px,
      var(--surface) 6px 9px
    );
  }

  /* Subfolder tiles: tinted by the share of tokens in flagged files. */
  .subfolder {
    background: color-mix(in oklab, var(--review) var(--flagged, 0%), var(--neutral));
    border-style: dashed;
  }

  @media (forced-colors: active) {
    .tile,
    .folder {
      border: 1px solid CanvasText;
    }
  }
</style>
