<script lang="ts">
  import { tierLabels } from '../lib/format'
  import type { Tier } from '../lib/types'

  let { tier, score }: { tier: Tier; score?: number } = $props()
</script>

<span class="badge {tier}">
  {#if score !== undefined}<span class="score">{score}</span>{/if}
  {tierLabels[tier]}
</span>

<style>
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.05rem 0.55rem;
    border-radius: 999px;
    border: 1px solid transparent;
    font-size: 0.8rem;
    font-weight: 600;
    white-space: nowrap;
  }

  .score {
    font-variant-numeric: tabular-nums;
  }

  .safe {
    background: var(--safe);
    color: var(--safe-strong);
    border-color: var(--safe-strong);
  }

  .review {
    background: var(--review);
    color: var(--review-strong);
    border-color: var(--review-strong);
  }

  .healthy {
    background: var(--healthy);
    border-color: var(--border);
  }
</style>
