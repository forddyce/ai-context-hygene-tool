<script lang="ts">
  import { signed } from '../lib/format'
  import type { ReceiptLine } from '../lib/types'

  let { lines }: { lines: ReceiptLine[] } = $props()
</script>

<div class="host">
  <ul class="receipt">
    {#each lines as line (line.rule)}
      <li>
        <span class="points" class:positive={line.points > 0} class:negative={line.points < 0}>
          {line.points === 0 ? '·' : signed(line.points)}
        </span>
        <span class="reason">{line.reason}</span>
        <code class="rule">{line.rule}</code>
      </li>
    {/each}
  </ul>
</div>

<style>
  .host {
    container-type: inline-size;
  }

  .receipt {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.2rem;
  }

  li {
    display: grid;
    grid-template-columns: 3rem 1fr auto;
    gap: 0.75rem;
    align-items: baseline;
    font-size: 0.9rem;
  }

  .points {
    font-family: var(--mono);
    font-weight: 700;
    text-align: end;
    font-variant-numeric: tabular-nums;
  }

  .positive {
    color: var(--safe-strong);
  }

  .negative {
    color: var(--value-strong);
  }

  .rule {
    color: var(--muted);
    font-size: 0.75rem;
  }

  @container (width < 36rem) {
    li {
      grid-template-columns: 2.5rem 1fr;
    }

    .rule {
      grid-column: 2;
    }
  }
</style>
