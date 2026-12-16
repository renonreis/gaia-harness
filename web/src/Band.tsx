// The band of a card: one pick per phase of its plan, in the colour of the
// function that does it. The colour says who, the shape says how it is: 1 px
// grey to do, 2 px full done, dashed undone, breathing at work, and a broken
// thread with two loose saffron ends where the card stopped.

import { useState } from 'react'
import type { Pick } from './api'
import { fnOf } from './functions'
import { BREATH_MS, CUT_MS, LOOSE_MS, WALK_MS } from './motion'

interface Props {
  picks: Pick[]
  /** Merged: the cut closes the band at its right end. */
  cut: boolean
  /** It just walked into its column: the cut and the loose ends arrive. */
  arrived: boolean
  faded: boolean
}

export function Band({ picks, cut, arrived, faded }: Props) {
  return (
    <div className={`relative mt-0.5 flex h-0.5 shrink-0 items-center gap-[3px] ${cut ? 'pr-1.5' : ''}`}>
      {picks.map((pick, index) => (
        <Segment key={index} pick={pick} arrived={arrived} faded={faded} />
      ))}
      {cut && (
        <span
          data-testid="cut"
          className="absolute top-[-3px] right-0 h-2 w-px origin-top bg-text"
          style={
            arrived
              ? { animation: `cut ${CUT_MS}ms ease-out ${WALK_MS}ms both` }
              : undefined
          }
        />
      )}
    </div>
  )
}

function Segment({ pick, arrived, faded }: { pick: Pick; arrived: boolean; faded: boolean }) {
  const color = fnOf(pick.phase).color
  const opacity = faded ? 'opacity-35' : ''
  switch (pick.state) {
    case 'todo':
      return <div className={`h-px flex-1 bg-warp ${opacity}`} />
    case 'done':
      return <div className={`h-0.5 flex-1 ${opacity}`} style={{ background: color }} />
    case 'undone':
      return <div className={`h-0 flex-1 border-t border-dashed ${opacity}`} style={{ borderTopColor: color }} />
    case 'broken':
      return <Broken color={color} debugged={pick.debugged} arrived={arrived} />
    case 'working':
      return pick.debugged ? (
        <div className="flex h-0.5 flex-1 items-center" data-testid="working">
          <i className="block h-0.5" style={{ flex: '3 1 0', background: color }} />
          <Breath className="block h-0.5" style={{ flex: '1.4 1 0', background: HADES }} />
          <i className="block h-px bg-warp" style={{ flex: '.6 1 0' }} />
        </div>
      ) : (
        <Breath className="h-0.5 flex-1" testid="working" style={{ background: color }} />
      )
  }
}

/** Every breathing pick follows one clock: its delay is taken once, when it
 *  appears, so it is in step with the others and a new render does not
 *  shift it. */
/** Breathes on the one clock every breathing thing shares. */
export function Breath({ className, style, testid }: { className: string; style: React.CSSProperties; testid?: string }) {
  const [delay] = useState(() => `-${Math.round(performance.now() % BREATH_MS)}ms`)
  return <i className={`breathe ${className}`} data-testid={testid} style={{ ...style, animationDelay: delay }} />
}

const HADES = fnOf('debug').color

/** The thread of the phase where the card stopped: what was woven, the fix
 *  of Hades spliced in when there was one, and the two loose ends. */
function Broken({ color, debugged, arrived }: { color: string; debugged: boolean; arrived: boolean }) {
  return (
    <div className="flex h-0.5 flex-1 items-center" data-testid="broken">
      <i className="block h-0.5" style={{ flex: '3 1 0', background: color }} />
      {debugged && <i className="block h-0.5" style={{ flex: '1.4 1 0', background: HADES }} />}
      <svg className="block shrink-0" width="5" height="16" viewBox="0 0 5 16" aria-hidden>
        <path d="M0 8C2.5 8 3.5 9.5 3.8 13.5" fill="none" stroke="var(--color-saffron)" strokeWidth="1.5" strokeLinecap="round" />
      </svg>
      <span
        className="block h-px w-1.5 shrink-0"
        style={arrived ? { animation: `gap ${LOOSE_MS}ms ease-out ${WALK_MS}ms both` } : undefined}
      />
      <svg className="block shrink-0" width="5" height="16" viewBox="0 0 5 16" aria-hidden>
        <path d="M5 8C2.5 8 1.5 6.5 1.2 2.5" fill="none" stroke="var(--color-saffron)" strokeWidth="1.5" strokeLinecap="round" />
      </svg>
      <i className="block h-px bg-warp" style={{ flex: '.6 1 0' }} />
    </div>
  )
}
