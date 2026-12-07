<script lang="ts">
  import { applyAction, previewAction, type ActionBody } from '../lib/api'
  import type { ActionKind, ActionOutcome, ActionResult } from '../lib/types'

  let {
    action,
    paths,
    onapplied,
    onclose,
  }: {
    action: ActionKind
    paths: string[]
    onapplied: (result: ActionResult) => void
    onclose: () => void
  } = $props()

  const titles: Record<ActionKind, string> = {
    ignore: 'Hide from agents',
    archive: 'Archive files',
    trash: 'Move to trash',
  }

  const hints: Record<ActionKind, string> = {
    ignore: 'Adds each path to the ignore mechanism of every agent detected in this repo. Files stay on disk. Reversible.',
    archive: 'Moves files into .ctx-archive/ (auto-added to .gitignore). Reversible with Restore.',
    trash: 'Moves files to the OS trash. Reversible from your OS trash.',
  }

  let dialog: HTMLDialogElement
  let claudeTarget = $state<'local' | 'shared'>('local')
  let plan = $state<ActionOutcome | null>(null)
  let result = $state<ActionOutcome | null>(null)
  let error = $state<string | null>(null)
  let busy = $state(false)

  export function open() {
    plan = null
    result = null
    error = null
    dialog.showModal()
    loadPreview()
  }

  function body(): ActionBody {
    const b: ActionBody = { action, paths }
    if (action === 'ignore') b.claude_target = claudeTarget
    return b
  }

  async function loadPreview() {
    busy = true
    error = null
    try {
      plan = await previewAction(body())
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }

  async function apply() {
    busy = true
    error = null
    try {
      const r = await applyAction(body())
      result = r.outcome
      onapplied(r)
    } catch (e) {
      error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }

  function close() {
    dialog.close()
    onclose()
  }
</script>

<dialog
  bind:this={dialog}
  oncancel={onclose}
  onclose={onclose}
  class="action-dialog"
  aria-labelledby="action-title"
>
  <h2 id="action-title">{titles[action]}</h2>
  <p class="muted">{hints[action]}</p>
  <p class="mono paths">{paths.length} path{paths.length === 1 ? '' : 's'} selected</p>

  {#if action === 'ignore' && !result}
    <fieldset class="claude-target">
      <legend>Claude Code deny rules go to</legend>
      <label>
        <input type="radio" name="claude-target" value="local" bind:group={claudeTarget} onchange={loadPreview} />
        <code>.claude/settings.local.json</code> (personal, default)
      </label>
      <label>
        <input type="radio" name="claude-target" value="shared" bind:group={claudeTarget} onchange={loadPreview} />
        <code>.claude/settings.json</code> (shared with the team)
      </label>
    </fieldset>
  {/if}

  {#if busy && !plan && !result}
    <p class="muted" aria-live="polite">Planning…</p>
  {:else if error}
    <p class="card notice" role="alert">{error}</p>
  {:else if result}
    <h3>Done</h3>
    {#if result.warnings.length}
      <ul class="warnings">
        {#each result.warnings as w (w)}<li>{w}</li>{/each}
      </ul>
    {/if}
    {#if result.entry_id}
      <p class="muted">
        Recorded as <code>{result.entry_id}</code> — undo it from the History view.
      </p>
    {/if}
    <div class="actions">
      <button type="button" onclick={close}>Close</button>
    </div>
  {:else if plan}
    <h3>This will change:</h3>
    <ul class="changes">
      {#each plan.changes as c, i (i)}
        <li><code>{c.file}</code> — {c.detail}</li>
      {/each}
    </ul>
    {#if plan.warnings.length}
      <ul class="warnings">
        {#each plan.warnings as w (w)}<li>{w}</li>{/each}
      </ul>
    {/if}
    <div class="actions">
      <button type="button" onclick={close} disabled={busy}>Cancel</button>
      <button
        type="button"
        class="primary"
        onclick={apply}
        disabled={busy || plan.changes.length === 0}
      >
        {busy ? 'Applying…' : `Apply ${plan.changes.length} change${plan.changes.length === 1 ? '' : 's'}`}
      </button>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    max-inline-size: 38rem;
    inline-size: min(38rem, 92vw);
    padding: 1.25rem;
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.55);
  }

  h2 {
    font-size: 1.1rem;
    margin-block: 0 0.4rem;
  }

  h3 {
    font-size: 0.95rem;
    margin-block: 1rem 0.4rem;
  }

  .paths {
    font-size: 0.85rem;
  }

  .changes,
  .warnings {
    margin: 0;
    padding-inline-start: 1.25rem;
    font-size: 0.9rem;
  }

  .warnings {
    color: var(--review-strong);
  }

  .notice {
    border-color: var(--safe-strong);
  }

  .claude-target {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.5rem 0.75rem;
    margin-block: 0.75rem;
    display: grid;
    gap: 0.4rem;
    font-size: 0.85rem;
  }

  .claude-target legend {
    font-size: 0.8rem;
    color: var(--muted);
    padding-inline: 0.3rem;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-block-start: 1rem;
  }

  .actions button {
    padding: 0.4rem 0.9rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  .actions .primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #0d1117;
    font-weight: 600;
  }
</style>
