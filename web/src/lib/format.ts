import type { FileKind, Tier } from './types'

const numberFormat = new Intl.NumberFormat('en-US')

export const thousands = (n: number) => numberFormat.format(n)

export const approx = (n: number) => `~${thousands(n)}`

export function bytes(n: number): string {
  const units = ['B', 'KB', 'MB', 'GB']
  let value = n
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit++
  }
  return unit === 0 ? `${n} B` : `${value.toFixed(1)} ${units[unit]}`
}

export function percent(part: number, total: number): string {
  return total === 0 ? '0%' : `${((part * 100) / total).toFixed(1)}%`
}

const relative = new Intl.RelativeTimeFormat('en', { numeric: 'auto' })

/** `then` and `now` are Unix timestamps in seconds. */
export function ago(then: number, now: number): string {
  const days = Math.floor((now - then) / 86_400)
  return relative.format(-days, 'day')
}

export const kindLabels: Record<FileKind, string> = {
  agent_instruction: 'Agent instructions',
  code: 'Code',
  test: 'Tests',
  docs: 'Docs',
  config: 'Config',
  lockfile: 'Lockfiles',
  data: 'Data',
  build: 'Build/cache',
  other: 'Other',
}

export const tierLabels: Record<Tier, string> = {
  safe: 'Safe to clean',
  review: 'Review first',
  healthy: 'Healthy',
}

export const signed = (n: number) => (n > 0 ? `+${n}` : `${n}`)
