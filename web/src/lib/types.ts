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
}

export interface FilePreview {
  path: string
  content: string
  truncated: boolean
}
