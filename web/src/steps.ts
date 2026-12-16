// What an open card says under its band: its last steps, each told by who did
// it, and what is left to do. The words are the ones docs/decisions.md
// settled; a step they do not cover is left out rather than guessed.

import type { Card, Step } from './api'
import { fnOf } from './functions'

export interface Line {
  /** A phase, whose function speaks, Gaia, or the person. */
  who: string | 'gaia' | 'you'
  secs: number | null
  text: string
}

export type Action = 'release' | 'retry' | 'remove' | 'pull_request' | 'approve' | 'reply'

const WRITES_CODE = ['develop', 'test', 'debug']

/** The name of a phase as a sentence says it. */
export function word(phase: string): string {
  return phase.replace(/^check_/, '')
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1)
}

/** A step that ended, in the words of who did it; null when nothing settled
 *  says what it means. */
export function ended(step: Step): Line | null {
  const line = (text: string): Line => ({ who: step.phase, secs: step.secs, text })
  if (step.phase === 'you') return { who: 'you', secs: null, text: step.said ?? 'Approved the spec.' }
  if (step.lost) return gaia(`${fnOf(step.phase).name}'s session was gone. A new one took it on.`)
  if (step.phase === 'check_review') {
    if (step.verdict === 'blocked') return line('Review blocked it.')
    if (step.verdict !== null && !step.verdict.startsWith('approve')) return null
  }
  if (step.phase === 'check_verify' && step.verdict !== null && step.verdict !== 'pass') return null
  if (WRITES_CODE.includes(step.phase) && step.checks_failed) return line('Wrote it. A check fails.')
  if (step.phase === 'document') return line('Wrote the pull request.')
  return line(`${capital(word(step.phase))} done.`)
}

function gaia(text: string): Line {
  return { who: 'gaia', secs: null, text }
}

/** Who Gaia passed the card to, for the call that is open. */
function passed(now: Step, before: Step | undefined, card: Card): Line {
  if (now.phase === 'debug') {
    if (before?.phase === 'check_review') return gaia('Passed it back to Hephaestus · develop.')
    return gaia(`Passed it to Hades · debug. Try ${now.attempt} of ${card.max_attempts}.`)
  }
  return gaia(`Passed it to ${fnOf(now.phase).name} · ${word(now.phase)}.`)
}

export function lines(card: Card, ceilingHit: boolean): Line[] {
  const steps = card.steps
  const last = steps.at(-1)
  const lastEnded = () => (last && !last.open ? ended(last) : null)
  const some = (...found: (Line | null)[]) => found.filter((line): line is Line => line !== null)
  switch (card.column) {
    case 'backlog':
      return [gaia('In the backlog. Nothing runs until you release it.')]
    case 'queue':
      if (ceilingHit) return [gaia('Waits for the daily ceiling. Running cards finish first.')]
      return [gaia(card.goes_on ? 'Goes on where it stopped.' : 'Waiting for a worker.')]
    case 'running': {
      if (!last) return []
      if (!last.open) return some(ended(last))
      const before = steps.at(-2)
      return some(before ? ended(before) : null, passed(last, before, card))
    }
    case 'needs_you': {
      if (card.state === 'waiting') {
        return some(lastEnded(), gaia('Stopped before Hephaestus · develop. Deep cards wait for your approval.'))
      }
      const out =
        card.status === 'checks_failed' && last && last.attempt >= card.max_attempts
          ? gaia(`Out of attempts. ${last.attempt} of ${card.max_attempts}.`)
          : null
      return some(lastEnded(), out)
    }
    case 'review':
      return some(lastEnded(), gaia('Checks passed. The pull request is open on GitHub; merging it is yours.'))
    case 'done':
      return [gaia(card.state === 'rejected' ? 'Closed on GitHub without merging.' : 'Merged on GitHub.')]
  }
}

/** What the person can do with an open card, the main action first. */
export function actions(card: Card): Action[] {
  switch (card.column) {
    case 'backlog':
      return ['release']
    case 'needs_you':
      if (card.state === 'waiting') return ['approve', 'reply']
      return card.takes_reply ? ['reply', 'retry', 'remove'] : ['retry', 'remove']
    case 'review': {
      const open: Action[] = card.pull_request ? ['pull_request'] : []
      return card.takes_reply ? [...open, 'reply'] : open
    }
    case 'done':
      return card.state === 'rejected' ? ['retry'] : []
    default:
      return []
  }
}
