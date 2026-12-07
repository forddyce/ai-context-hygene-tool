import type { FilePreview, Report } from './types'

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
