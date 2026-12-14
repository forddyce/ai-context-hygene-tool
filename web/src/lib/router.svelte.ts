// Minimal hash router: `#/view?key=value`. Hash routing needs no server support, so the
// embedded server only has to serve index.html.

export type View = 'overview' | 'treemap' | 'findings' | 'drift' | 'deps' | 'file' | 'history'

const VIEWS: View[] = ['overview', 'treemap', 'findings', 'drift', 'deps', 'file', 'history']

function parse(): { view: View; params: URLSearchParams } {
  const raw = location.hash.slice(1) || '/'
  const [path, query = ''] = raw.split('?', 2)
  const name = path.replace(/^\//, '') as View
  return { view: VIEWS.includes(name) ? name : 'overview', params: new URLSearchParams(query) }
}

export const route = $state(parse())

addEventListener('hashchange', () => {
  Object.assign(route, parse())
})

export function href(view: View, params: Record<string, string | number | undefined> = {}): string {
  const query = new URLSearchParams()
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined && value !== '') query.set(key, String(value))
  }
  const qs = query.toString()
  return `#/${view}${qs ? `?${qs}` : ''}`
}

export const fileHref = (path: string, line?: number | null) =>
  href('file', { path, line: line ?? undefined })
