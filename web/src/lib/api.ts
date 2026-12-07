import type {
  ActionKind,
  ActionOutcome,
  ActionResult,
  AgentKind,
  ClaudeTarget,
  FilePreview,
  Manifest,
  Report,
  RestoreResult,
} from './types'

export class ApiError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message)
  }
}

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, { credentials: 'same-origin', ...init })
  if (!res.ok) {
    throw new ApiError((await res.text()) || res.statusText, res.status)
  }
  return res.json() as Promise<T>
}

export const fetchReport = () => request<Report>('/api/report')

export const rescan = () => request<Report>('/api/rescan', { method: 'POST' })

export const fetchFile = (path: string) =>
  request<FilePreview>(`/api/file?path=${encodeURIComponent(path)}`)

export interface ActionBody {
  action: ActionKind
  paths: string[]
  agents?: AgentKind[]
  claude_target?: ClaudeTarget
}

const post = <T>(url: string, body: unknown) =>
  request<T>(url, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  })

export const previewAction = (body: ActionBody) =>
  post<ActionOutcome>('/api/actions/preview', body)

export const applyAction = (body: ActionBody) => post<ActionResult>('/api/actions/apply', body)

export const fetchManifest = () => request<Manifest>('/api/manifest')

export const restore = (id: string | null) => post<RestoreResult>('/api/restore', { id })
