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
}

export interface Board {
  project: string
  spent_usd: number
  ceiling_usd: number
  cards: Card[]
}

export async function fetchBoard(signal: AbortSignal): Promise<Board> {
  const response = await fetch('/api/board', { signal, cache: 'no-store' })
  if (!response.ok) throw new Error(`gaia serve answered ${response.status}`)
  return (await response.json()) as Board
}
