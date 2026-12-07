import { ApiError, fetchReport, rescan as rescanApi } from './api'
import type { Report } from './types'

export const app = $state({
  report: null as Report | null,
  error: null as string | null,
  /** The session cookie is missing or invalid. */
  unauthorized: false,
  loading: true,
  rescanning: false,
})

function fail(e: unknown) {
  app.unauthorized = e instanceof ApiError && e.status === 401
  app.error = e instanceof Error ? e.message : String(e)
}

export async function load() {
  app.loading = true
  try {
    app.report = await fetchReport()
    app.error = null
  } catch (e) {
    fail(e)
  } finally {
    app.loading = false
  }
}

export async function rescan() {
  app.rescanning = true
  try {
    app.report = await rescanApi()
    app.error = null
  } catch (e) {
    fail(e)
  } finally {
    app.rescanning = false
  }
}
