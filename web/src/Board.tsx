// The six columns. A card that changes column walks to it in one movement of
// 560 ms while the others make room; nothing flashes to confirm it. A card
// opens in place in 200 ms, and Esc closes the open ones.

import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { Board as BoardData, Card as CardData, Column } from './api'
import { Card } from './Card'
import type { SendReply } from './ReplyBox'
import { ENTER_MS, OPEN_MS, WALK_MS, reducedMotion } from './motion'
import type { Action } from './steps'

export const COLUMNS: { key: Column; name: string }[] = [
  { key: 'backlog', name: 'Backlog' },
  { key: 'queue', name: 'Queue' },
  { key: 'needs_you', name: 'Needs you' },
  { key: 'running', name: 'Running' },
  { key: 'review', name: 'Review' },
  { key: 'done', name: 'Done' },
]

interface Props {
  board: BoardData
  /** Whether what changed since the last data should move. Not after the
   *  connection comes back: then the board just updates. */
  animate: boolean
  onAct?: (id: number, action: Action) => void
  onReply?: SendReply
  onDetails?: (id: number) => void
  /** Whether Esc is the board's: not while the New card panel is open. */
  keys?: boolean
}

interface Place {
  x: number
  y: number
  h: number
}

export function Board({ board, animate, onAct, onReply, onDetails, keys = true }: Props) {
  const nodes = useRef(new Map<number, HTMLDivElement>())
  const places = useRef(new Map<number, Place>())
  const [open, setOpen] = useState<Set<number>>(() => new Set())
  // Set when a card opens or closes, so the next layout resizes in 200 ms.
  const resizing = useRef(false)
  const toggle = (id: number) => {
    resizing.current = true
    setOpen((was) => {
      const now = new Set(was)
      if (now.has(id)) now.delete(id)
      else now.add(id)
      return now
    })
  }

  useEffect(() => {
    if (!keys) return
    const key = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      setOpen((was) => {
        if (was.size === 0) return was
        resizing.current = true
        return new Set()
      })
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [keys])
  const columns = useRef<Map<number, Column> | null>(null)
  const area = useRef<HTMLDivElement>(null)

  const first = columns.current === null
  const arrived = new Set<number>()
  if (columns.current) {
    for (const card of board.cards) {
      const before = columns.current.get(card.id)
      if (animate && before !== undefined && before !== card.column) arrived.add(card.id)
    }
  }

  useLayoutEffect(() => {
    const origin = area.current?.getBoundingClientRect()
    const scroll = { x: area.current?.scrollLeft ?? 0, y: area.current?.scrollTop ?? 0 }
    const still = reducedMotion()
    const resized = resizing.current
    resizing.current = false
    for (const [id, node] of nodes.current) {
      const rect = node.getBoundingClientRect()
      const now = {
        x: rect.left - (origin?.left ?? 0) + scroll.x,
        y: rect.top - (origin?.top ?? 0) + scroll.y,
        h: rect.height,
      }
      const before = places.current.get(id)
      places.current.set(id, now)
      if (still) continue
      if (first) {
        node.animate([{ opacity: 0 }, { opacity: 1 }], { duration: ENTER_MS, easing: 'ease-out' })
        continue
      }
      if (!before || (!animate && !resized)) continue
      const dx = before.x - now.x
      const dy = before.y - now.y
      const grew = before.h !== now.h
      if (dx === 0 && dy === 0 && !(resized && grew)) continue
      const from: Keyframe = { transform: `translate(${dx}px, ${dy}px)` }
      const to: Keyframe = { transform: 'none' }
      if (resized && grew) {
        from.height = `${before.h}px`
        to.height = `${now.h}px`
      }
      node.animate([from, to], {
        duration: resized ? OPEN_MS : WALK_MS,
        easing: 'cubic-bezier(.3,.7,.2,1)',
      })
      if (arrived.has(id)) node.style.zIndex = '5'
      else node.style.zIndex = ''
    }
    columns.current = new Map(board.cards.map((card) => [card.id, card.column]))
  })

  const ceilingHit = board.spent_usd >= board.ceiling_usd
  return (
    <div ref={area} className="relative flex flex-1 items-start gap-3 overflow-auto px-6 pt-5 pb-6">
      {COLUMNS.map((column) => {
        const cards = board.cards.filter((card) => card.column === column.key)
        return (
          <section key={column.key} className="flex w-[185px] shrink-0 flex-col gap-2" aria-label={column.name}>
            <ColumnHead name={column.name} count={cards.length} needs={column.key === 'needs_you'} />
            {cards.map((card: CardData) => (
              <Card
                key={card.id}
                card={card}
                ceilingHit={ceilingHit}
                arrived={arrived.has(card.id)}
                open={open.has(card.id)}
                onToggle={toggle}
                onAct={onAct}
                onReply={onReply}
                onDetails={onDetails}
                ref={(node) => {
                  if (node) nodes.current.set(card.id, node)
                  else nodes.current.delete(card.id)
                }}
              />
            ))}
          </section>
        )
      })}
    </div>
  )
}

export function ColumnHead({ name, count, needs }: { name: string; count: number | null; needs: boolean }) {
  return (
    <div className="flex h-7 shrink-0 items-center gap-2 text-13 leading-4 font-medium">
      {name}
      <span className={`font-mono text-12 font-normal ${needs ? 'text-text' : 'text-dim'} ${count === null ? 'opacity-0' : ''}`}>
        {count ?? 0}
      </span>
    </div>
  )
}
