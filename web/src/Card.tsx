// One card on the board. What it says under its text depends on its column;
// numbers are in Geist Mono. A click on it opens it in place, with its last
// steps and what the person can do; a click on those does not close it.

import { useState } from 'react'
import type { Card as CardData } from './api'
import { Band } from './Band'
import { duration, usd } from './format'
import { fnOf } from './functions'
import { Reading, ReplyBox, type SendReply } from './ReplyBox'
import { type Action, actions, lines, type Line } from './steps'

interface Props {
  card: CardData
  /** The daily ceiling is reached, so the queue waits for it. */
  ceilingHit: boolean
  arrived: boolean
  open?: boolean
  onToggle?: (id: number) => void
  /** Does what the person asked of the card. */
  onAct?: (id: number, action: Action) => void
  onReply?: SendReply
  onDetails?: (id: number) => void
  ref?: React.Ref<HTMLDivElement>
}

export function Card({ card, ceilingHit, arrived, open = false, onToggle, onAct, onReply, onDetails, ref }: Props) {
  const closed = card.state === 'rejected'
  const stopped = card.column === 'needs_you'
  const onRelease = onAct && ((id: number) => onAct(id, 'release'))
  return (
    <div
      ref={ref}
      data-card={card.id}
      aria-expanded={onToggle ? open : undefined}
      onClick={(event) => {
        if (!onToggle || (event.target as Element).closest('[data-open-part], a, button')) return
        onToggle(card.id)
      }}
      className={[
        'relative flex flex-col gap-1.5 overflow-hidden rounded-lg border p-3 [overflow-wrap:anywhere]',
        open ? 'border-line2 bg-panel' : closed ? 'border-line bg-card-closed' : 'border-line bg-card',
        onToggle && !open ? 'cursor-pointer' : '',
        stopped && !open ? 'pb-4' : '',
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
      {open && <OpenPart card={card} ceilingHit={ceilingHit} onAct={onAct} onReply={onReply} onDetails={onDetails} />}
    </div>
  )
}

/** The last steps and the actions, under the band of an open card. Details
 *  opens its drawer. */
function OpenPart({
  card,
  ceilingHit,
  onAct,
  onReply,
  onDetails,
}: {
  card: CardData
  ceilingHit: boolean
  onAct?: (id: number, action: Action) => void
  onReply?: SendReply
  onDetails?: (id: number) => void
}) {
  const [replying, setReplying] = useState(false)
  const said = lines(card, ceilingHit)
  const can = actions(card).filter((action) => action !== 'reply' || onReply)
  const act = (action: Action) => onAct?.(card.id, action)
  const retry = card.has_work ? 'Retry' : 'Retry from the start'
  const details = onDetails && (
    <button type="button" onClick={() => onDetails(card.id)} className="text-12 text-muted">
      Details
    </button>
  )
  const stopped = card.column === 'needs_you'
  const replyFirst = stopped && can[0] === 'reply'
  const first = can.includes('release') ? (
    <Button onClick={() => act('release')}>Release</Button>
  ) : can.includes('approve') ? (
    <Button onClick={() => setReplying(true)}>Reply</Button>
  ) : replyFirst ? (
    <span className="flex items-center gap-1.5">
      <Button onClick={() => act('retry')}>{retry}</Button>
      <Button onClick={() => act('remove')}>Remove</Button>
    </span>
  ) : can.includes('remove') ? (
    <Button onClick={() => act('remove')}>Remove</Button>
  ) : card.column === 'done' && can.includes('retry') ? (
    <Button neutral onClick={() => act('retry')}>
      Retry
    </Button>
  ) : null
  return (
    <div data-open-part className="flex cursor-default flex-col">
      {said.length > 0 && (
        <div className="mt-3.5 flex flex-col gap-3 border-t border-line pt-3">
          {said.map((line, at) => (
            <StepLine key={at} line={line} />
          ))}
        </div>
      )}
      {replying && onReply ? (
        <div className="mt-3">
          <ReplyBox card={card} onSend={onReply} onCancel={() => setReplying(false)} />
        </div>
      ) : (can.length > 0 || details) && (
        <div className="mt-3 flex flex-col gap-2">
          {can.includes('approve') && (
            <Button primary onClick={() => act('approve')}>
              Approve spec
            </Button>
          )}
          {replyFirst && (
            <Button primary onClick={() => setReplying(true)}>
              Reply
            </Button>
          )}
          {stopped && !replyFirst && can.includes('retry') && (
            <Button primary onClick={() => act('retry')}>
              {retry}
            </Button>
          )}
          {can.includes('pull_request') && card.pull_request && (
            <a
              href={card.pull_request}
              target="_blank"
              rel="noreferrer"
              className="inline-flex h-[26px] items-center gap-1.5 self-start rounded-md border border-line2 bg-chip px-2.5 text-12 font-medium whitespace-pre text-text"
            >
              Open pull request
              <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
                <path d="M3 1.5H8.5V7M8.5 1.5L1.5 8.5" fill="none" stroke="var(--color-muted)" strokeWidth="1.2" />
              </svg>
            </a>
          )}
          {card.column === 'review' && can.includes('reply') && (
            <span className="self-start">
              <Button neutral onClick={() => setReplying(true)}>
                Reply
              </Button>
            </span>
          )}
          {(first || details) && (
            <ActRow>
              {first}
              {details}
            </ActRow>
          )}
          {card.state === 'waiting' && <Reading card={card} only="spec" />}
        </div>
      )}
    </div>
  )
}

function StepLine({ line }: { line: Line }) {
  if (line.who === 'you') return <YouLine line={line} />
  const fn = line.who === 'gaia' ? null : fnOf(line.who)
  return (
    <div className="flex flex-col gap-1 text-12">
      <div className="flex items-center justify-between">
        <span className="flex items-center gap-1.5 whitespace-pre text-soft">
          {fn ? (
            <span className="h-0.5 w-2.5 shrink-0" style={{ background: fn.color }} />
          ) : (
            <svg width="10" height="10" viewBox="0 0 14 14" aria-hidden>
              <path d="M1 3H13M1 7H13M1 11H13M4 1V13M10 1V13" fill="none" stroke="var(--color-muted)" />
            </svg>
          )}
          {fn ? fn.name : 'Gaia'}
        </span>
        {line.secs !== null && <span className="font-mono whitespace-pre text-dim">{duration(line.secs)}</span>}
      </div>
      <span className={`leading-[17px] ${fn ? 'text-muted' : 'text-soft'}`}>{line.text}</span>
    </div>
  )
}

/** What the person answered, under their name. */
function YouLine({ line }: { line: Line }) {
  return (
    <div className="flex flex-col gap-1 text-12">
      <span className="whitespace-pre text-soft">You</span>
      <span className="leading-[17px] whitespace-pre-wrap text-text">{line.text}</span>
    </div>
  )
}

function ActRow({ children }: { children: React.ReactNode }) {
  return <div className="flex items-center justify-between">{children}</div>
}

function Button({
  primary = false,
  neutral = false,
  onClick,
  children,
}: {
  primary?: boolean
  neutral?: boolean
  onClick: () => void
  children: React.ReactNode
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={[
        'inline-flex h-[26px] items-center justify-center gap-1.5 rounded-md border px-2.5 text-12 whitespace-pre',
        primary
          ? 'w-full border-saffron bg-saffron font-medium text-ink'
          : neutral
            ? 'border-line2 bg-chip font-medium text-text'
            : 'border-line2 text-text',
      ].join(' ')}
    >
      {children}
    </button>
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
          left={
            <span className="text-muted">
              {ceilingHit ? 'Waits for the ceiling' : card.goes_on ? 'Goes on where it stopped' : 'Waiting for a worker'}
            </span>
          }
          right={<span className="font-mono whitespace-pre text-dim">{card.depth}</span>}
        />
      )
    case 'needs_you':
      return (
        <Row
          left={
            <span className="whitespace-pre text-saffron">
              {card.state === 'waiting' ? 'Approve the spec' : card.takes_reply ? 'Reply or retry' : 'Retry or remove'}
            </span>
          }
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
