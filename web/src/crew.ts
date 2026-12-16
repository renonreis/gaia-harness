// What the drawer of a card says: Gaia on top, the lead, and one cell for
// each function, in four groups. The words are the ones of the storyboard's
// frames and of the prototype docs/decisions.md accepted; the stopped cards
// follow the frame of their own state.

import type { Card, Limits, Step } from './api'
import { duration, usd } from './format'
import { fnOf } from './functions'
import type { Action } from './steps'
import { word } from './steps'

export const GROUPS = ['SPEC', 'CODE', 'CHECK', 'SHIP']

/** Where each function sits: its group and its row in it. */
export const CREW: { phase: string; col: number; row: number }[] = [
  { phase: 'scope', col: 0, row: 0 },
  { phase: 'audit', col: 0, row: 1 },
  { phase: 'architect', col: 0, row: 2 },
  { phase: 'develop', col: 1, row: 0 },
  { phase: 'test', col: 1, row: 1 },
  { phase: 'debug', col: 1, row: 2 },
  { phase: 'check_verify', col: 2, row: 0 },
  { phase: 'check_review', col: 2, row: 1 },
  { phase: 'document', col: 3, row: 0 },
  { phase: 'sync', col: 3, row: 1 },
]

export type CellState = 'wait' | 'skip' | 'call' | 'done' | 'work' | 'stop'

export interface Cell {
  state: CellState
  text: string
}

export type PillKind = 'watch' | 'needs' | 'pr' | 'idle' | 'sent'

export interface Lead {
  pill: [PillKind, string]
  main: string | null
  report: string | null
  /** The function the lit line runs to, if any. */
  to: string | null
  /** The line to `to` breaks on the way, with two loose ends. */
  broken: boolean
  /** A stop before anyone worked: the line breaks just below Gaia. */
  brokenAtGaia: boolean
  stopped: boolean
  actions: Action[]
}

/** A clock that runs: always minutes and seconds, as "0m 11s". */
export function clock(secs: number): string {
  const s = Math.max(0, Math.floor(secs))
  return `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, '0')}s`
}

function ended(card: Card): Step[] {
  return card.steps.filter((step) => !step.open)
}

function plan(card: Card): string[] {
  return card.picks.map((pick) => pick.phase)
}

/** Where a stopped card stopped: the function of its last call. */
export function stoppedAt(card: Card): string | null {
  // A spec that waits is no failure: nothing broke.
  if (card.column !== 'needs_you' || card.state === 'waiting') return null
  return card.steps.at(-1)?.phase ?? null
}

function lastAttempt(card: Card): number {
  return card.steps.at(-1)?.attempt ?? 0
}

function reviewRounds(card: Card): number {
  return card.steps.filter((step) => step.phase === 'check_review').length
}

function firstClause(text: string): string {
  const line = text.split('\n')[0].replace(/^the card was refused: /, '')
  return line.split(/\.\s/)[0].replace(/\.$/, '')
}

/** What the cell of the function that stopped the card says. */
function stopText(card: Card, limits: Limits, phase: string): string {
  const tries = `${lastAttempt(card)} of ${card.max_attempts}`
  switch (card.status) {
    case 'checks_failed':
      return `Stopped · ${tries}`
    case 'verify_failed':
      return `Fail · ${tries}`
    case 'review_failed':
      return `Blocked · ${reviewRounds(card)} of ${limits.review_rounds}`
    case 'phase_failed':
      return phase === 'architect' ? `No spec · ${tries}` : `Stopped · ${tries}`
    case 'budget_exceeded':
      return 'Over ceiling'
    case 'timed_out':
      return 'Timed out'
    case 'agent_error':
      return 'Agent error'
    default:
      return 'Stopped'
  }
}

export function crew(card: Card, limits: Limits, now: number): Record<string, Cell> {
  const planned = plan(card)
  const cells: Record<string, Cell> = {}
  for (const { phase } of CREW) {
    cells[phase] = planned.includes(phase) ? { state: 'wait', text: 'Waiting' } : { state: 'skip', text: 'Skipped' }
  }
  cells.debug = { state: 'call', text: 'On failure only' }

  const spent = new Map<string, { secs: number; cost: number }>()
  for (const step of ended(card)) {
    const was = spent.get(step.phase) ?? { secs: 0, cost: 0 }
    spent.set(step.phase, { secs: was.secs + (step.secs ?? 0), cost: was.cost + step.cost_usd })
  }
  const done = (phase: string): Cell => {
    const sums = spent.get(phase)
    return { state: 'done', text: sums ? `${duration(sums.secs)} · ${usd(sums.cost)}` : 'Done' }
  }

  for (const pick of card.picks) {
    if (pick.state === 'done' || pick.state === 'undone') cells[pick.phase] = done(pick.phase)
  }
  // A phase that ran and failed its checks has no done pick, but it ran.
  for (const phase of spent.keys()) {
    if (cells[phase]?.state === 'wait') cells[phase] = done(phase)
  }
  if (spent.has('debug')) cells.debug = done('debug')
  const finished = card.column === 'review' || card.column === 'done'
  if (finished && !spent.has('debug')) cells.debug = { state: 'call', text: 'Not called' }

  if (card.column === 'running') {
    const review = ended(card).filter((step) => step.phase === 'check_review').at(-1)
    if (review?.verdict === 'blocked') cells.check_review = { state: 'done', text: 'Blocked it' }
    const open = card.steps.at(-1)
    if (open?.open) {
      const secs = open.started_ms !== null ? (now - open.started_ms) / 1000 : 0
      const label = open.phase === 'debug' ? `Try ${open.attempt}` : 'Working'
      cells[open.phase] = { state: 'work', text: `${label} · ${clock(secs)}` }
    }
  }

  if (card.column === 'needs_you') {
    const at = stoppedAt(card)
    const reached = new Set(ended(card).map((step) => step.phase))
    for (const phase of planned) {
      if (cells[phase].state === 'wait' && !reached.has(phase)) cells[phase] = { state: 'wait', text: 'Not reached' }
    }
    if (!spent.has('debug')) cells.debug = { state: 'call', text: 'Not called' }
    if (at && cells[at]) cells[at] = { state: 'stop', text: stopText(card, limits, at) }
  }
  return cells
}

function reportOf(step: Step | undefined): string {
  if (!step) return '↪ You · released it'
  if (step.phase === 'you') return step.said === null ? '↪ You · approved the spec' : '↪ You · replied'
  const name = fnOf(step.phase).name
  if (step.checks_failed) return `↪ ${name} · a check fails`
  if (step.phase === 'check_review' && step.verdict === 'blocked') return '↪ Poseidon · review blocked it'
  return `↪ ${name} · ${word(step.phase)} done${step.secs !== null ? `, ${duration(step.secs)}` : ''}`
}

function stopLead(card: Card, limits: Limits): Lead {
  if (card.state === 'waiting') {
    return {
      pill: ['needs', 'Needs you'],
      main: 'Stopped before Hephaestus · develop. Deep cards wait for your approval.',
      report: reportOf(ended(card).at(-1)),
      to: null,
      broken: false,
      brokenAtGaia: false,
      stopped: true,
      actions: ['approve', 'reply'],
    }
  }
  const at = stoppedAt(card)
  const name = at ? fnOf(at).name : ''
  const tries = `${lastAttempt(card)} of ${card.max_attempts}`
  const base: Lead = {
    pill: ['needs', 'Needs you'],
    main: null,
    report: null,
    to: at,
    broken: at !== null,
    brokenAtGaia: at === null,
    stopped: true,
    actions: card.takes_reply ? ['reply', 'retry', 'remove'] : ['retry', 'remove'],
  }
  const reason = firstClause(card.reason)
  switch (card.status) {
    case 'checks_failed':
      return { ...base, main: `Out of attempts. ${tries}.`, report: `↪ ${name} · a check still fails` }
    case 'verify_failed':
      return { ...base, main: 'It does not do what the card asks.', report: `↪ Poseidon · saw it fail, ${tries}` }
    case 'review_failed':
      return {
        ...base,
        main: 'The reviewer still sees a blocker.',
        report: `↪ Poseidon · Blocked, round ${reviewRounds(card)} of ${limits.review_rounds}`,
      }
    case 'phase_failed':
      return at === 'architect'
        ? { ...base, main: 'Minerva did not leave a spec.', report: `↪ Minerva · no spec, ${tries}` }
        : { ...base, main: card.reason ? `${capital(reason)}.` : null }
    case 'budget_exceeded': {
      const phase = at ? word(at) : ''
      return {
        ...base,
        main: `Reached the ceiling of ${usd(limits.ceilings[card.depth])}.`,
        report: at ? `↪ ${name} · ${phase}, at ${usd(card.cost_usd)}` : null,
      }
    }
    case 'timed_out':
      return { ...base, main: `${name} took too long.`, report: `↪ ${name} · no end after ${limits.timeout_minutes} min` }
    case 'agent_error':
      return { ...base, main: 'Claude Code failed.', report: at && reason ? `↪ ${name} · ${reason}` : null }
    case 'blocked':
      return at === null
        ? {
            ...base,
            main: 'A guard stopped it before it ran.',
            report: reason ? `↪ Input guard · ${reason}` : null,
            actions: ['remove'],
          }
        : { ...base, main: card.reason ? `${capital(reason)}.` : null }
    default:
      return { ...base, main: card.reason ? `${capital(reason)}.` : null }
  }
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1)
}

export function lead(card: Card, limits: Limits, ceilingHit: boolean): Lead {
  const plain: Lead = {
    pill: ['idle', ''],
    main: null,
    report: null,
    to: null,
    broken: false,
    brokenAtGaia: false,
    stopped: false,
    actions: [],
  }
  const last = ended(card).at(-1)
  switch (card.column) {
    case 'backlog':
      return {
        ...plain,
        pill: ['idle', 'Backlog'],
        main: 'Nothing runs until you release it.',
        report: '↪ You · added the card',
        actions: ['release'],
      }
    case 'queue':
      return {
        ...plain,
        pill: ['idle', 'Queue'],
        main: ceilingHit ? 'Waits for the daily ceiling.' : card.goes_on ? 'Goes on where it stopped.' : 'Waiting for a worker.',
        report: '↪ You · released it',
      }
    case 'running': {
      const open = card.steps.at(-1)
      if (!open?.open) return { ...plain, pill: ['watch', 'Delegating'], report: reportOf(last) }
      return {
        ...plain,
        pill: ['watch', 'Watching'],
        main: `${fnOf(open.phase).name} has the baton`,
        report: reportOf(last),
        to: open.phase,
      }
    }
    case 'needs_you':
      return stopLead(card, limits)
    case 'review':
      return {
        ...plain,
        pill: ['pr', 'PR open'],
        main: 'Pull request open',
        report: last ? reportOf(last) : null,
        actions: [...(card.pull_request ? (['pull_request'] as Action[]) : []), ...(card.takes_reply ? (['reply'] as Action[]) : [])],
      }
    case 'done':
      return card.state === 'rejected'
        ? { ...plain, pill: ['idle', 'Closed'], main: 'Closed without merging', report: '↪ GitHub · closed' }
        : { ...plain, pill: ['pr', 'Merged'], main: 'Merged on GitHub', report: '↪ GitHub · merged' }
  }
}

/** The line under the title: time and cost against the card's ceiling. */
export function total(card: Card, limits: Limits, now: number): string {
  const ceiling = usd(limits.ceilings[card.depth])
  const spent = `${usd(card.cost_usd)} of ${ceiling}`
  switch (card.column) {
    case 'backlog':
    case 'queue':
      return `Not started · $0.00 of ${ceiling}`
    case 'needs_you':
      if (card.state === 'waiting') return card.secs !== null ? `${duration(card.secs)} · ${spent}` : spent
      return `${lastAttempt(card)} of ${card.max_attempts} tries · ${spent}`
    case 'running': {
      const secs = card.started_ms !== null ? (now - card.started_ms) / 1000 : 0
      return `${duration(secs)} · ${spent}`
    }
    default:
      return card.secs !== null ? `${duration(card.secs)} · ${spent}` : spent
  }
}

export function heading(card: Card): string {
  const count = card.picks.length
  return `${card.depth} · ${count} phase${count === 1 ? '' : 's'}`
}

export function footer(limits: Limits): string {
  return `Up to ${limits.max_attempts} attempts · ${limits.timeout_minutes} min per call`
}
