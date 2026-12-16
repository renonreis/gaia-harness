// @vitest-environment jsdom
// The movement of the board: a card that changes column walks in 560 ms, and
// what it brings (the loose ends, the cut) arrives after the walk. jsdom has
// no layout, so each card is placed by its column and its place in it.

import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { LIMITS } from './fixtures'
import type { Board as BoardData, Card } from './api'
import { Board } from './Board'

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean
}
globalThis.IS_REACT_ACT_ENVIRONMENT = true

function card(id: number, column: Card['column'], state: Card['state']): Card {
  return {
    id,
    title: `Card ${id}`,
    description: '',
    depth: 'quick',
    column,
    state,
    reason: '',
    pull_request: null,
    picks: [
      { phase: 'develop', state: state === 'failed' ? 'broken' : 'done', debugged: false },
      { phase: 'check_verify', state: 'todo', debugged: false },
    ],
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
  }
}

function board(cards: Card[]): BoardData {
  return { project: 'textkit', spent_usd: 0, ceiling_usd: 20, cards, limits: LIMITS }
}

const BEFORE = board([card(1, 'running', 'running'), card(2, 'running', 'running'), card(3, 'review', 'review')])
const AFTER = board([card(1, 'needs_you', 'failed'), card(2, 'running', 'running'), card(3, 'done', 'done')])

let root: Root
let host: HTMLDivElement
let walks: { id: string; duration: number }[]
let reduced = false

beforeEach(() => {
  walks = []
  reduced = false
  window.matchMedia = ((query: string) => ({
    matches: reduced && query.includes('reduce'),
    addEventListener() {},
    removeEventListener() {},
  })) as unknown as typeof window.matchMedia
  HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
    const node = this.closest('[data-card]')
    if (!node || node !== this) return new DOMRect(0, 0, 0, 0)
    const section = node.parentElement!
    const x = [...section.parentElement!.children].indexOf(section) * 197
    const y = [...section.children].indexOf(node) * 120
    return new DOMRect(x, y, 185, 100)
  }
  Element.prototype.animate = function (this: Element, frames: Keyframe[], options?: number | KeyframeAnimationOptions) {
    const duration = typeof options === 'number' ? options : Number(options?.duration ?? 0)
    if (String(frames[0]?.transform ?? '').startsWith('translate')) {
      walks.push({ id: (this as HTMLElement).dataset.card ?? '', duration })
    }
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

function show(data: BoardData, animate = true) {
  act(() => root.render(<Board board={data} animate={animate} />))
}

describe('a change of column', () => {
  it('is one walk of 560 ms for the card that moved', () => {
    show(BEFORE)
    show(AFTER)
    const moved = walks.filter((walk) => walk.id === '1' || walk.id === '3')
    expect(moved.map((walk) => walk.id).sort()).toEqual(['1', '3'])
    for (const walk of walks) expect(walk.duration).toBe(560)
  })

  it('brings the loose ends and the cut after the walk', () => {
    show(BEFORE)
    show(AFTER)
    const broken = host.querySelector('[data-card="1"] [data-testid="broken"] span')
    expect((broken as HTMLElement).style.animation).toContain('300ms')
    expect((broken as HTMLElement).style.animation).toContain('560ms')
    const cut = host.querySelector('[data-card="3"] [data-testid="cut"]') as HTMLElement
    expect(cut.style.animation).toContain('200ms')
  })

  it('does not move under reduced motion', () => {
    reduced = true
    show(BEFORE)
    show(AFTER)
    expect(walks).toEqual([])
  })

  it('does not move when the board comes back after a lost connection', () => {
    show(BEFORE)
    show(AFTER, false)
    expect(walks).toEqual([])
    const cut = host.querySelector('[data-card="3"] [data-testid="cut"]') as HTMLElement
    expect(cut.style.animation).toBe('')
  })
})

describe('breathing', () => {
  function working(debugged: boolean): BoardData {
    const running = card(1, 'running', 'running')
    running.working = debugged ? 'debug' : 'check_verify'
    running.picks = [
      { phase: 'develop', state: debugged ? 'working' : 'done', debugged },
      { phase: 'check_verify', state: debugged ? 'todo' : 'working', debugged: false },
    ]
    return board([running, card(2, 'needs_you', 'failed'), card(3, 'review', 'review')])
  }

  it('is only for the pick at work', () => {
    show(working(false))
    const breathing = host.querySelectorAll('.breathe')
    expect(breathing).toHaveLength(1)
    expect(breathing[0].closest('[data-card]')?.getAttribute('data-card')).toBe('1')
    expect(host.querySelector('[data-card="1"]')?.textContent).toContain('Poseidon')
  })

  it('is the fix of Hades inside the pick it mends', () => {
    show(working(true))
    const breathing = host.querySelectorAll('.breathe')
    expect(breathing).toHaveLength(1)
    expect((breathing[0] as HTMLElement).style.background).toContain('154, 130, 201')
    expect(host.querySelector('[data-card="1"]')?.textContent).toContain('Hades')
  })

  it('keeps its clock when the board is drawn again', () => {
    show(working(false))
    const before = (host.querySelector('.breathe') as HTMLElement).style.animationDelay
    show(working(false))
    expect((host.querySelector('.breathe') as HTMLElement).style.animationDelay).toBe(before)
  })
})
