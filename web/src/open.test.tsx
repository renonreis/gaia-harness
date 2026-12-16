// @vitest-environment jsdom
// The open card: what it says, by column, and what it lets the person do.
// Each sentence is one docs/decisions.md settled.

import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { LIMITS } from './fixtures'
import type { Board as BoardData, Card, Step } from './api'
import { Board } from './Board'
import { actions, lines } from './steps'

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean
}
globalThis.IS_REACT_ACT_ENVIRONMENT = true

function step(phase: string, more: Partial<Step> = {}): Step {
  return {
    phase,
    attempt: 1,
    secs: 30,
    cost_usd: 0.1,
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
    title: 'Fix the wrap',
    description: '',
    depth: 'quick',
    column,
    state: states[column],
    reason: '',
    pull_request: null,
    picks: [{ phase: 'develop', state: 'todo', debugged: false }],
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

const said = (one: Card, ceilingHit = false) => lines(one, ceilingHit).map((line) => line.text)

describe('what an open card says', () => {
  it('says a backlog card waits for its release and a queued one for a worker', () => {
    expect(said(card('backlog'))).toEqual(['In the backlog. Nothing runs until you release it.'])
    expect(said(card('queue'))).toEqual(['Waiting for a worker.'])
    expect(said(card('queue'), true)).toEqual(['Waits for the daily ceiling. Running cards finish first.'])
  })

  it('tells of the last step done and who Gaia passed the card to', () => {
    const running = card('running', {
      steps: [step('develop'), step('check_verify', { verdict: 'pass' }), step('test', { open: true, secs: null })],
    })
    expect(lines(running, false)).toEqual([
      { who: 'check_verify', secs: 30, text: 'Verify done.' },
      { who: 'gaia', secs: null, text: 'Passed it to Artemis · test.' },
    ])
  })

  it('counts the tries when Hades fixes a check that fails', () => {
    const running = card('running', {
      steps: [step('develop', { checks_failed: true, committed: false }), step('debug', { attempt: 2, open: true })],
    })
    expect(said(running)).toEqual(['Wrote it. A check fails.', 'Passed it to Hades · debug. Try 2 of 3.'])
  })

  it('sends the card back to its author when the review blocks it', () => {
    const running = card('running', {
      max_attempts: 4,
      steps: [step('develop'), step('check_review', { verdict: 'blocked' }), step('debug', { attempt: 2, open: true })],
    })
    expect(said(running)).toEqual(['Review blocked it.', 'Passed it back to Hephaestus · develop.'])
  })

  it('says nothing it was not given words for', () => {
    const failed = card('needs_you', { status: 'verify_failed', steps: [step('check_verify', { verdict: 'fail' })] })
    expect(said(failed)).toEqual([])
    const between = card('running', { steps: [] })
    expect(said(between)).toEqual([])
  })

  it('says a card stopped when it ran out of attempts', () => {
    const failed = card('needs_you', {
      status: 'checks_failed',
      steps: [step('develop', { checks_failed: true }), step('debug', { attempt: 3, checks_failed: true, secs: 21 })],
    })
    expect(lines(failed, false)).toEqual([
      { who: 'debug', secs: 21, text: 'Wrote it. A check fails.' },
      { who: 'gaia', secs: null, text: 'Out of attempts. 3 of 3.' },
    ])
  })

  it('leaves merging to the person and tells how the pull request ended', () => {
    const review = card('review', { steps: [step('develop'), step('document')] })
    expect(said(review)).toEqual([
      'Wrote the pull request.',
      'Checks passed. The pull request is open on GitHub; merging it is yours.',
    ])
    expect(said(card('done'))).toEqual(['Merged on GitHub.'])
    expect(said(card('done', { state: 'rejected' }))).toEqual(['Closed on GitHub without merging.'])
  })
})

describe('what an open card lets the person do', () => {
  it('follows the store: release a backlog card, retry or remove a stopped one', () => {
    expect(actions(card('backlog'))).toEqual(['release'])
    expect(actions(card('queue'))).toEqual([])
    expect(actions(card('needs_you'))).toEqual(['retry', 'remove'])
    expect(actions(card('running'))).toEqual([])
    expect(actions(card('review', { pull_request: 'https://example.invalid/pr/1' }))).toEqual(['pull_request'])
    expect(actions(card('done'))).toEqual([])
    expect(actions(card('done', { state: 'rejected' }))).toEqual(['retry'])
  })
})

let root: Root
let host: HTMLDivElement
let animations: { id: string; duration: number; height: boolean }[]
let reduced: boolean

beforeEach(() => {
  animations = []
  reduced = false
  window.matchMedia = ((query: string) => ({
    matches: reduced && query.includes('reduce'),
    addEventListener() {},
    removeEventListener() {},
  })) as unknown as typeof window.matchMedia
  // An open card is taller, and the cards below it move down.
  HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
    const node = this.closest('[data-card]')
    if (!node || node !== this) return new DOMRect(0, 0, 0, 0)
    const section = node.parentElement!
    const above = [...section.querySelectorAll('[data-card]')].slice(0, [...section.children].indexOf(node) - 1)
    const height = (one: Element) => (one.getAttribute('aria-expanded') === 'true' ? 260 : 100)
    const y = above.reduce((sum, one) => sum + height(one) + 8, 0)
    return new DOMRect(0, y, 185, height(node))
  }
  Element.prototype.animate = function (this: Element, frames: Keyframe[], options?: number | KeyframeAnimationOptions) {
    animations.push({
      id: (this as HTMLElement).dataset.card ?? '',
      duration: typeof options === 'number' ? options : Number(options?.duration ?? 0),
      height: frames[0]?.height !== undefined,
    })
    return {} as Animation
  }
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

function show(cards: Card[], onAct?: (id: number, action: string) => void) {
  const data: BoardData = { project: 'textkit', spent_usd: 0, ceiling_usd: 20, cards, limits: LIMITS }
  act(() => root.render(<Board board={data} animate onAct={onAct} />))
}

const node = (id: number) => host.querySelector<HTMLElement>(`[data-card="${id}"]`)!

describe('opening a card', () => {
  it('opens it in place in 200 ms and moves the cards below with it', () => {
    show([card('needs_you', { id: 1 }), card('needs_you', { id: 2 })])
    animations = []
    act(() => node(1).click())
    expect(node(1).getAttribute('aria-expanded')).toBe('true')
    expect(node(1).textContent).toContain('Retry from the start')
    const grown = animations.find((one) => one.id === '1')
    expect(grown).toEqual({ id: '1', duration: 200, height: true })
    expect(animations.find((one) => one.id === '2')?.duration).toBe(200)
  })

  it('stays open when the person acts on it, and Esc closes it', () => {
    const asked: [number, string][] = []
    show([card('needs_you', { id: 4 })], (id, action) => asked.push([id, action]))
    act(() => node(4).click())
    const button = [...node(4).querySelectorAll('button')].find((one) => one.textContent === 'Remove')!
    act(() => button.click())
    expect(asked).toEqual([[4, 'remove']])
    expect(node(4).getAttribute('aria-expanded')).toBe('true')
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    })
    expect(node(4).getAttribute('aria-expanded')).toBe('false')
  })

  it('retries a card that passed without starting it over', () => {
    show([card('needs_you', { id: 5, has_work: true })])
    act(() => node(5).click())
    const labels = [...node(5).querySelectorAll('button')].map((one) => one.textContent)
    expect(labels).toContain('Retry')
    expect(labels).not.toContain('Retry from the start')
  })

  it('does not move under reduced motion', () => {
    reduced = true
    show([card('backlog', { id: 1 }), card('backlog', { id: 2 })])
    act(() => node(1).click())
    expect(animations).toEqual([])
    expect(node(1).textContent).toContain('In the backlog.')
  })
})
