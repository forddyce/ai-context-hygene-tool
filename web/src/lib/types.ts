// Mirrors the serde types in crates/ctx-clean-core/src/model.rs (schema_version 1).

export type FileKind =
  | 'agent_instruction'
  | 'code'
  | 'test'
  | 'docs'
  | 'config'
  | 'lockfile'
  | 'data'
  | 'build'
  | 'other'

export type Tier = 'healthy' | 'review' | 'safe'

export interface FileGit {
  tracked: boolean
  last_commit_time: number | null
  commits_since: number | null
}

export interface ReceiptLine {
  rule: string
  points: number
  reason: string
}

export interface FileRecord {
  path: string
  kind: FileKind
  bytes: number
  tokens: number
  always_loaded: boolean
  modified_time: number | null
  git: FileGit | null
  score: number
  tier: Tier
  receipt: ReceiptLine[]
  protected: string | null
}

export interface GitSummary {
  total_commits: number
  head_commit_time: number | null
  history_truncated: boolean
}

export interface Totals {
  files: number
  bytes: number
  tokens: number
  always_loaded_tokens: number
  skipped_binary: number
  skipped_unreadable: number
}

export interface TierSummary {
  safe_files: number
  safe_tokens: number
  review_files: number
  review_tokens: number
}

export interface KindSummary {
  kind: FileKind
  files: number
  tokens: number
}

export interface DriftFinding {
  rule: string
  path: string
  line: number | null
  message: string
}

export interface DepFinding {
  rule: string
  package: string
  manifest: string | null
  imported_by: string[]
  message: string
}

export interface Report {
  schema_version: number
  tool_version: string
  root: string
  generated_at: number
  token_estimator: string
  git: GitSummary | null
  totals: Totals
  tiers: TierSummary
  by_kind: KindSummary[]
  files: FileRecord[]
  drift: DriftFinding[]
  deps: DepFinding[]
}

export interface FilePreview {
  path: string
  content: string
  truncated: boolean
}

// Action types mirror crates/ctx-clean-core/src/actions.rs.

export type ActionKind = 'ignore' | 'archive' | 'trash'
export type AgentKind = 'cursor' | 'aider' | 'jet_brains' | 'gemini' | 'claude' | 'windsurf'
export type ClaudeTarget = 'local' | 'shared'

export interface PlannedChange {
  file: string
  detail: string
}

export interface ActionOutcome {
  dry_run: boolean
  changes: PlannedChange[]
  warnings: string[]
  entry_id: string | null
}

export interface ActionResult {
  outcome: ActionOutcome
  report: Report
}

export interface ManifestItem {
  path: string
  target: string | null
  rule: string | null
  agent: AgentKind | null
}

export interface ManifestEntry {
  id: string
  time: number
  action: ActionKind
  items: ManifestItem[]
  undone: boolean
  undone_time: number | null
}

export interface Manifest {
  version: number
  entries: ManifestEntry[]
}

export interface RestoreOutcome {
  restored: string[]
  warnings: string[]
}

export interface RestoreResult {
  outcome: RestoreOutcome
  report: Report
}
