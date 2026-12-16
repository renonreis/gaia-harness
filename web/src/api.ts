// What `gaia serve` answers on /api/board. The shapes follow
// src/serve/board.rs.

export type Column = 'backlog' | 'queue' | 'needs_you' | 'running' | 'review' | 'done'
export type PickState = 'todo' | 'done' | 'undone' | 'broken' | 'working'

export interface Pick {
  phase: string
  state: PickState
  debugged: boolean
}

export interface Card {
  id: number
  title: string
  description: string
  depth: 'quick' | 'standard' | 'deep'
  column: Column
  state: 'backlog' | 'ready' | 'running' | 'review' | 'done' | 'rejected' | 'failed'
  reason: string
  pull_request: string | null
  picks: Pick[]
  /** The phase an agent works on now; `debug` while it fixes a failure. */
  working: string | null
  cost_usd: number
  secs: number | null
  updated_ms: number
  /** The calls of its last run, in order. */
  steps: Step[]
  /** How its last run ended, such as `checks_failed`; null while it runs. */
  status: string | null
  /** The attempts its last run may take, with the rounds a reviewer asked for. */
  max_attempts: number
  /** It holds work that passed, so a retry only publishes it. */
  has_work: boolean
  /** When its last run started. */
  started_ms: number | null
}

export interface Step {
  /** The phase's name in the log; `debug` for a fix. */
  phase: string
  attempt: number
  secs: number | null
  cost_usd: number
  committed: boolean
  checks_failed: boolean
  /** What a verify or a review concluded, in lower case. */
  verdict: string | null
  open: boolean
  started_ms: number | null
}

export interface Board {
  project: string
  spent_usd: number
  ceiling_usd: number
  cards: Card[]
  limits: Limits
}

/** What the configuration promises a card. */
export interface Limits {
  max_attempts: number
  timeout_minutes: number
  review_rounds: number
  ceilings: Record<Card['depth'], number>
  /** The model of each phase, by its name in the log. */
  models: Record<string, string>
}

export async function fetchBoard(signal: AbortSignal): Promise<Board> {
  const response = await fetch('/api/board', { signal, cache: 'no-store' })
  if (!response.ok) throw new Error(`gaia serve answered ${response.status}`)
  return (await response.json()) as Board
}

/** The token gaia serve put in the page. Only this page can read it, and a
 *  write without it is refused. */
function token(): string {
  return document.querySelector<HTMLMetaElement>('meta[name="gaia-token"]')?.content ?? ''
}

export interface Answer<T> {
  ok: boolean
  status: number
  data: T & { error?: string }
}

async function send<T>(method: string, path: string, body?: unknown): Promise<Answer<T>> {
  const headers: Record<string, string> = { 'X-Gaia-Token': token() }
  if (body !== undefined) headers['Content-Type'] = 'application/json'
  const response = await fetch(path, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
    cache: 'no-store',
  })
  const data = (await response.json().catch(() => ({}))) as T & { error?: string }
  return { ok: response.ok, status: response.status, data }
}

export type Depth = Card['depth']

export interface NewCard {
  text: string
  labels: string[]
  depth?: Depth
  release: boolean
  accept_flagged: boolean
}

export type Refusal = 'empty' | 'refused' | 'flagged'

export function addCard(card: NewCard) {
  return send<{ id: number; state: string; refusal?: Refusal }>('POST', '/api/cards', card)
}

export function route(text: string, labels: string[]) {
  return send<{ depth: Depth; routed_by: string }>('POST', '/api/route', { text, labels })
}

export function release(id: number) {
  return send<{ id: number }>('POST', `/api/cards/${id}/release`)
}

export function retry(id: number) {
  return send<{ id: number }>('POST', `/api/cards/${id}/retry`)
}

export function remove(id: number) {
  return send<{ id: number }>('DELETE', `/api/cards/${id}`)
}
