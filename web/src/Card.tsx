// One card on the board. What it says under its text depends on its column;
// numbers are in Geist Mono.

import type { Card as CardData } from './api'
import { Band } from './Band'
import { duration, usd } from './format'
import { fnOf } from './functions'

interface Props {
  card: CardData
  /** The daily ceiling is reached, so the queue waits for it. */
  ceilingHit: boolean
  arrived: boolean
  /** Puts a backlog card in the queue. */
  onRelease?: (id: number) => void
  ref?: React.Ref<HTMLDivElement>
}

export function Card({ card, ceilingHit, arrived, onRelease, ref }: Props) {
  const closed = card.state === 'rejected'
  const stopped = card.column === 'needs_you'
  return (
    <div
      ref={ref}
      data-card={card.id}
      className={[
        'relative flex flex-col gap-1.5 overflow-hidden rounded-lg border border-line p-3 [overflow-wrap:anywhere]',
        closed ? 'bg-card-closed' : 'bg-card',
        stopped ? 'pb-4' : '',
      ].join(' ')}
    >
      <span className={`text-14 font-medium ${closed ? 'text-muted' : 'text-text'}`}>{card.title}</span>
      {stopped && card.reason ? (
        <span className="text-12 leading-[17px] text-soft">{card.reason}</span>
      ) : (
        card.description && (
          <span className={`line-clamp-3 text-13 ${closed ? 'text-dim' : 'text-muted'}`}>{card.description}</span>
        )
      )}
      <Meta card={card} ceilingHit={ceilingHit} onRelease={onRelease} />
      <Band picks={card.picks} cut={card.state === 'done'} arrived={arrived} faded={closed} />
    </div>
  )
}

function Meta({
  card,
  ceilingHit,
  onRelease,
}: {
  card: CardData
  ceilingHit: boolean
  onRelease?: (id: number) => void
}) {
  const spent = card.secs === null ? usd(card.cost_usd) : `${duration(card.secs)} · ${usd(card.cost_usd)}`
  switch (card.column) {
    case 'backlog':
      return (
        <Row
          left={<span className="whitespace-pre text-muted">{card.depth}</span>}
          right={
            onRelease ? (
              <button
                type="button"
                onClick={() => onRelease(card.id)}
                className="whitespace-pre text-soft underline decoration-faint underline-offset-3"
              >
                Release
              </button>
            ) : (
              <span className="font-mono whitespace-pre text-dim">{phases(card.picks.length)}</span>
            )
          }
        />
      )
    case 'queue':
      return (
        <Row
          left={<span className="text-muted">{ceilingHit ? 'Waits for the ceiling' : 'Waiting for a worker'}</span>}
          right={<span className="font-mono whitespace-pre text-dim">{card.depth}</span>}
        />
      )
    case 'needs_you':
      return (
        <Row
          left={<span className="whitespace-pre text-saffron">Retry or remove</span>}
          right={<span className="font-mono whitespace-pre text-muted">{usd(card.cost_usd)}</span>}
        />
      )
    case 'running':
      return (
        <Row
          left={card.working ? <Who phase={card.working} /> : <span className="whitespace-pre text-muted">{card.depth}</span>}
          right={<span className="font-mono whitespace-pre text-muted">{usd(card.cost_usd)}</span>}
        />
      )
    case 'review':
      return (
        <Row
          left={<span className="whitespace-pre text-soft">PR open</span>}
          right={<span className="font-mono whitespace-pre text-muted">{spent}</span>}
        />
      )
    case 'done': {
      const closed = card.state === 'rejected'
      return (
        <Row
          left={<span className={`whitespace-pre ${closed ? 'text-dim' : 'text-soft'}`}>{closed ? 'Closed' : 'Merged'}</span>}
          right={<span className={`font-mono whitespace-pre ${closed ? 'text-dim' : 'text-muted'}`}>{spent}</span>}
        />
      )
    }
  }
}

/** Who is at work: the thread of their function and their name. */
function Who({ phase }: { phase: string }) {
  const fn = fnOf(phase)
  return (
    <span className="flex items-center gap-1.5 whitespace-pre text-soft">
      <span className="h-0.5 w-2.5 shrink-0" style={{ background: fn.color }} />
      {fn.name}
    </span>
  )
}

function phases(count: number): string {
  return `${count} phase${count === 1 ? '' : 's'}`
}

function Row({ left, right }: { left: React.ReactNode; right: React.ReactNode }) {
  return (
    <div className="flex items-start justify-between gap-2 pt-1 text-12">
      {left}
      {right}
    </div>
  )
}
