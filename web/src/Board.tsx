// The six columns. A card that changes column walks to it in one movement of
// 560 ms while the others make room; nothing flashes to confirm it.

import { useLayoutEffect, useRef } from 'react'
import type { Board as BoardData, Card as CardData, Column } from './api'
import { Card } from './Card'
import { ENTER_MS, WALK_MS, reducedMotion } from './motion'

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
  onRelease?: (id: number) => void
}

export function Board({ board, animate, onRelease }: Props) {
  const nodes = useRef(new Map<number, HTMLDivElement>())
  const places = useRef(new Map<number, { x: number; y: number }>())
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
    for (const [id, node] of nodes.current) {
      const rect = node.getBoundingClientRect()
      const now = { x: rect.left - (origin?.left ?? 0) + scroll.x, y: rect.top - (origin?.top ?? 0) + scroll.y }
      const before = places.current.get(id)
      places.current.set(id, now)
      if (still) continue
      if (first) {
        node.animate([{ opacity: 0 }, { opacity: 1 }], { duration: ENTER_MS, easing: 'ease-out' })
        continue
      }
      if (!animate || !before) continue
      const dx = before.x - now.x
      const dy = before.y - now.y
      if (dx === 0 && dy === 0) continue
      node.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }], {
        duration: WALK_MS,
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
                onRelease={onRelease}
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
