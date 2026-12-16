// @vitest-environment jsdom
// The drawer: what Gaia and each function say, by the state of the card, and
// the pulses that carry it from one function to the next.

import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import type { Card, Step } from './api'
import { clock, crew, footer, heading, lead, total } from './crew'
import { Drawer } from './Drawer'
import { LIMITS } from './fixtures'

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean
}
globalThis.IS_REACT_ACT_ENVIRONMENT = true

function step(phase: string, more: Partial<Step> = {}): Step {
  return {
    phase,
    attempt: 1,
    secs: 19,
    cost_usd: 0.14,
    committed: true,
    checks_failed: false,
    verdict: null,
    open: false,
    started_ms: null,
    said: null,
    lost: false,
    ...more,
  }
}

const QUICK = ['develop', 'check_verify', 'document']

function card(column: Card['column'], more: Partial<Card> = {}): Card {
  const states: Record<Card['column'], Card['state']> = {
    backlog: 'backlog',
    queue: 'ready',
    needs_you: 'failed',
    running: 'running',
    review: 'review',
    done: 'done',
  }
  return {
    id: 1,
    title: 'Fix the failing stats_lines test',
    description: '',
    depth: 'quick',
    column,
    state: states[column],
    reason: '',
    pull_request: null,
    picks: QUICK.map((phase) => ({ phase, state: 'todo', debugged: false })),
    working: null,
    cost_usd: 0,
    secs: null,
    updated_ms: 0,
    steps: [],
    status: null,
    max_attempts: 3,
    has_work: false,
    started_ms: null,
    takes_reply: false,
    reply_to: null,
    goes_on: false,
    has_spec: false,
    has_review: false,
    has_log: false,
    ...more,
  }
}

const texts = (one: Card, now = 0) =>
  Object.fromEntries(Object.entries(crew(one, LIMITS, now)).map(([phase, cell]) => [phase, cell.text]))

describe('the crew', () => {
  it('waits for what the plan holds, skips the rest and keeps Hades on call', () => {
    const cells = texts(card('backlog'))
    expect(cells.develop).toBe('Waiting')
    expect(cells.architect).toBe('Skipped')
    expect(cells.debug).toBe('On failure only')
  })

  it('shows the time and cost of what is done, and a clock on who works', () => {
    const running = card('running', {
      picks: [
        { phase: 'develop', state: 'done', debugged: false },
        { phase: 'check_verify', state: 'working', debugged: false },
        { phase: 'document', state: 'todo', debugged: false },
      ],
      steps: [step('develop'), step('check_verify', { open: true, secs: null, started_ms: 1_000 })],
    })
    const cells = crew(running, LIMITS, 21_000)
    expect(cells.develop).toEqual({ state: 'done', text: '19s · $0.14' })
    expect(cells.check_verify).toEqual({ state: 'work', text: 'Working · 0m 20s' })
  })

  it('counts the try of Hades while he fixes', () => {
    const running = card('running', {
      steps: [step('develop', { checks_failed: true }), step('debug', { attempt: 2, open: true, started_ms: 0 })],
    })
    expect(texts(running, 11_000).debug).toBe('Try 2 · 0m 11s')
    expect(texts(running, 11_000).develop).toBe('19s · $0.14')
  })

  it('marks the function that stopped the card, and what it never reached', () => {
    const stopped = card('needs_you', {
      status: 'checks_failed',
      picks: [
        { phase: 'develop', state: 'broken', debugged: true },
        { phase: 'check_verify', state: 'todo', debugged: false },
        { phase: 'document', state: 'todo', debugged: false },
      ],
      steps: [
        step('develop', { checks_failed: true }),
        step('debug', { attempt: 2, checks_failed: true }),
        step('debug', { attempt: 3, checks_failed: true }),
      ],
    })
    const cells = crew(stopped, LIMITS, 0)
    expect(cells.debug).toEqual({ state: 'stop', text: 'Stopped · 3 of 3' })
    expect(cells.develop).toEqual({ state: 'done', text: '19s · $0.14' })
    expect(cells.check_verify.text).toBe('Not reached')
    expect(cells.document.text).toBe('Not reached')
    expect(cells.architect.text).toBe('Skipped')
  })

  it('says each stop in the words of its own frame', () => {
    const stop = (status: string, last: Step) => card('needs_you', { status, steps: [last] })
    expect(texts(stop('verify_failed', step('check_verify', { attempt: 3 }))).check_verify).toBe('Fail · 3 of 3')
    expect(texts(stop('phase_failed', step('architect', { attempt: 3 }))).architect).toBe('No spec · 3 of 3')
    expect(texts(stop('budget_exceeded', step('test'))).test).toBe('Over ceiling')
    expect(texts(stop('timed_out', step('develop'))).develop).toBe('Timed out')
    expect(texts(stop('agent_error', step('document'))).document).toBe('Agent error')
    expect(texts(stop('review_failed', step('check_review'))).check_review).toBe('Blocked · 1 of 1')
  })

  it('says Hades was not called on a card that passed without him', () => {
    expect(texts(card('review')).debug).toBe('Not called')
  })
})

describe('Gaia', () => {
  it('watches who has the baton and reports the last hand-over', () => {
    const running = card('running', {
      steps: [step('develop', { secs: 150 }), step('check_verify', { open: true })],
    })
    const gaia = lead(running, LIMITS, false)
    expect(gaia.pill).toEqual(['watch', 'Watching'])
    expect(gaia.main).toBe('Poseidon has the baton')
    expect(gaia.report).toBe('↪ Hephaestus · develop done, 2m 30s')
    expect(gaia.to).toBe('check_verify')
  })

  it('asks the person to act on a stopped card, in the words of its frame', () => {
    const stopped = card('needs_you', {
      status: 'checks_failed',
      steps: [step('develop', { checks_failed: true }), step('debug', { attempt: 3, checks_failed: true })],
    })
    const gaia = lead(stopped, LIMITS, false)
    expect(gaia.pill).toEqual(['needs', 'Needs you'])
    expect(gaia.main).toBe('Out of attempts. 3 of 3.')
    expect(gaia.report).toBe('↪ Hades · a check still fails')
    expect(gaia.broken).toBe(true)
    expect(gaia.actions).toEqual(['retry', 'remove'])

    const timed = lead(card('needs_you', { status: 'timed_out', steps: [step('develop')] }), LIMITS, false)
    expect(timed.main).toBe('Hephaestus took too long.')
    expect(timed.report).toBe('↪ Hephaestus · no end after 45 min')
  })

  it('breaks the line below itself when a guard stopped the card before it ran', () => {
    const blocked = card('needs_you', { status: 'blocked', reason: 'the card holds 1 secret(s). It would reach the model' })
    const gaia = lead(blocked, LIMITS, false)
    expect(gaia.main).toBe('A guard stopped it before it ran.')
    expect(gaia.report).toBe('↪ Input guard · the card holds 1 secret(s)')
    expect(gaia.brokenAtGaia).toBe(true)
    expect(gaia.actions).toEqual(['remove'])
  })

  it('leaves the pull request to the person and says how it ended', () => {
    expect(lead(card('review', { pull_request: 'x' }), LIMITS, false).actions).toEqual(['pull_request'])
    expect(lead(card('done'), LIMITS, false).main).toBe('Merged on GitHub')
    expect(lead(card('done', { state: 'rejected' }), LIMITS, false).report).toBe('↪ GitHub · closed')
  })
})

describe('the head and the foot', () => {
  it('says the depth, the time and cost against the ceiling and the promise of each call', () => {
    expect(heading(card('backlog'))).toBe('quick · 3 phases')
    expect(total(card('queue'), LIMITS, 0)).toBe('Not started · $0.00 of $1.00')
    expect(total(card('needs_you', { cost_usd: 0.74, steps: [step('debug', { attempt: 3 })] }), LIMITS, 0)).toBe(
      '3 of 3 tries · $0.74 of $1.00',
    )
    expect(total(card('review', { secs: 333, cost_usd: 2.02, depth: 'deep' }), LIMITS, 0)).toBe('5m 33s · $2.02 of $3.50')
    expect(footer(LIMITS)).toBe('Up to 3 attempts · 45 min per call')
    expect(clock(65)).toBe('1m 05s')
  })
})

let root: Root
let host: HTMLDivElement
let reduced: boolean

beforeEach(() => {
  reduced = false
  window.matchMedia = ((query: string) => ({
    matches: reduced && query.includes('reduce'),
    addEventListener() {},
    removeEventListener() {},
  })) as unknown as typeof window.matchMedia
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

function show(one: Card, more: { open?: boolean; lost?: boolean; onClose?: () => void } = {}) {
  act(() =>
    root.render(
      <Drawer
        card={one}
        open={more.open ?? true}
        limits={LIMITS}
        ceilingHit={false}
        lost={more.lost ?? false}
        onClose={more.onClose ?? (() => {})}
        onAct={() => {}}
        onReply={async () => null}
      />,
    ),
  )
}

const working = (phase: string, started = 0) =>
  card('running', { steps: [step('develop'), step(phase, { open: true, started_ms: started })] })

describe('the drawer', () => {
  it('hangs every function from Gaia and lights the line to who works', () => {
    show(working('check_verify'))
    expect(host.querySelectorAll('[data-cell]')).toHaveLength(10)
    expect(host.querySelector('[data-cell="check_verify"]')?.getAttribute('data-state')).toBe('work')
    expect(host.querySelector('[data-testid="lit"]')).not.toBeNull()
    expect(host.textContent).toContain('Up to 3 attempts · 45 min per call')
  })

  it('carries the card with two pulses when it passes to the next function', () => {
    show(working('check_verify'))
    show(card('running', { steps: [step('develop'), step('check_verify'), step('document', { open: true })] }))
    expect(host.querySelectorAll('[data-testid="pulse"]')).toHaveLength(2)
  })

  it('carries nothing under reduced motion or with the connection lost', () => {
    reduced = true
    show(working('check_verify'))
    show(working('document'))
    expect(host.querySelectorAll('[data-testid="pulse"]')).toHaveLength(0)
    reduced = false
    show(working('check_verify'), { lost: true })
    show(working('document'), { lost: true })
    expect(host.querySelectorAll('[data-testid="pulse"]')).toHaveLength(0)
  })

  it('breaks the line on a stopped card', () => {
    show(card('needs_you', { status: 'checks_failed', steps: [step('develop', { attempt: 3, checks_failed: true })] }))
    expect(host.querySelector('[data-testid="broken"]')).not.toBeNull()
    expect(host.textContent).toContain('Retry from the start')
  })

  it('closes on Esc', () => {
    let closed = 0
    show(working('check_verify'), { onClose: () => (closed += 1) })
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    })
    expect(closed).toBe(1)
  })
})
