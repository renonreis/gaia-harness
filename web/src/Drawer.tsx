// The drawer of a card, from scene 04: Gaia on top as the lead, and each
// function in its group, hung from Gaia's bus. The line Gaia lit runs to who
// has the card; on a stopped card it breaks on the way. When the card passes
// from one function to the next with the drawer open, two pulses of 600 ms
// carry it: from the function up to Gaia, and from Gaia down to the next.

import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { Card, Limits } from './api'
import { Breath } from './Band'
import { CREW, type Cell, crew, footer, GROUPS, heading, type Lead, lead, total } from './crew'
import { fnOf } from './functions'
import { reducedMotion } from './motion'
import { Reading, ReplyBox, type SendReply } from './ReplyBox'
import { type Action, word } from './steps'

export const DRAWER_MS = 320
export const VEIL_MS = 200
export const PULSE_MS = 600

const WIDTH = 560
const COLX = [0, 143, 286, 429]
const MIDDLE = WIDTH / 2
const SAFFRON = '#E9B44C'

interface Props {
  card: Card | null
  open: boolean
  limits: Limits
  ceilingHit: boolean
  /** Nothing breathes, no clock runs and nothing can be done. */
  lost: boolean
  onClose: () => void
  onAct: (id: number, action: Action) => void
  onReply: SendReply
}

/** A clock for the drawer, every second while something runs. */
function useNow(running: boolean): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!running) return
    setNow(Date.now())
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [running])
  return now
}

export function Drawer({ card, open, limits, ceilingHit, lost, onClose, onAct, onReply }: Props) {
  useEffect(() => {
    if (!open) return
    const key = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose()
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [open, onClose])

  const now = useNow(open && !lost && card?.column === 'running')
  return (
    <>
      <div
        aria-hidden
        onClick={onClose}
        className={`absolute inset-0 z-30 bg-[#060709] transition-opacity duration-[200ms] ${
          open ? 'opacity-55' : 'pointer-events-none opacity-0'
        }`}
      />
      <aside
        role="dialog"
        aria-label="Details"
        aria-hidden={!open}
        className={`absolute top-0 right-0 bottom-0 z-40 flex w-[600px] flex-col border-l border-[#23252B] bg-field transition-transform duration-[320ms] ease-[cubic-bezier(.16,.84,.3,1)] ${
          open ? 'translate-x-0' : 'pointer-events-none translate-x-[101%]'
        } ${lost ? 'lost' : ''}`}
      >
        {card && (
          <>
            <header className="flex flex-col gap-2 border-b border-line px-6 pt-6 pb-5">
              <div className="flex items-center justify-between">
                <span className="font-mono text-12 text-muted">{heading(card)}</span>
                <button
                  type="button"
                  onClick={onClose}
                  className="h-5 rounded border border-line2 px-1.5 font-mono text-12 leading-[18px] text-muted"
                >
                  Esc
                </button>
              </div>
              <span className="text-20 leading-[26px] font-semibold tracking-[-0.01em]">{card.title}</span>
              <span className="font-mono text-12 text-muted">{total(card, limits, now)}</span>
            </header>
            <div className="overflow-auto px-5 pt-6 pb-5">
              <Diagram
                card={card}
                lead={lead(card, limits, ceilingHit)}
                cells={crew(card, limits, now)}
                models={limits.models}
                lost={lost}
                open={open}
                onAct={(action) => onAct(card.id, action)}
                onReply={onReply}
              />
            </div>
            <footer className="mt-auto flex items-center border-t border-line px-6 pt-3.5 pb-[18px] text-13 text-dim">
              {footer(limits)}
            </footer>
          </>
        )}
      </aside>
    </>
  )
}

function Diagram({
  card,
  lead: gaia,
  cells,
  models,
  lost,
  open,
  onAct,
  onReply,
}: {
  card: Card
  lead: Lead
  cells: Record<string, Cell>
  models: Record<string, string>
  lost: boolean
  open: boolean
  onAct: (action: Action) => void
  onReply: SendReply
}) {
  const leadBox = useRef<HTMLDivElement>(null)
  const [leadH, setLeadH] = useState(92)
  useLayoutEffect(() => {
    const height = leadBox.current?.offsetHeight
    if (height && height !== leadH) setLeadH(height)
  })

  const bus = leadH + 20
  const rowTop = (row: number) => leadH + 56 + row * 84
  const rowMid = (row: number) => rowTop(row) + 36
  const place = (phase: string) => CREW.find((one) => one.phase === phase)!
  const down = (phase: string) => {
    const { col, row } = place(phase)
    const x = COLX[col] + 4
    return `M${MIDDLE} ${leadH}V${bus}H${x}V${rowMid(row)}H${x + 10}`
  }
  const up = (phase: string) => {
    const { col, row } = place(phase)
    const x = COLX[col] + 4
    return `M${x + 10} ${rowMid(row)}H${x}V${bus}H${MIDDLE}V${leadH}`
  }

  // The bus, each group's spine as far as its last member that may work,
  // and a stub to each cell; what is skipped or only on call is dashed.
  const solid = [`M${MIDDLE} ${leadH}V${bus}M4 ${bus}H433`]
  const dashed: string[] = []
  for (let col = 0; col < 4; col++) {
    const members = CREW.filter((one) => one.col === col)
    const x = COLX[col] + 4
    const quiet = (phase: string) => ['skip', 'call'].includes(cells[phase].state)
    const lastSolid = Math.max(-1, ...members.filter((one) => !quiet(one.phase)).map((one) => one.row))
    const last = Math.max(...members.map((one) => one.row))
    const brokenHere = gaia.broken && gaia.to !== null && place(gaia.to).col === col
    if (lastSolid >= 0 && !brokenHere) solid.push(`M${x} ${bus}V${rowMid(lastSolid)}`)
    if (last > lastSolid) dashed.push(`M${x} ${lastSolid >= 0 ? rowMid(lastSolid) : bus}V${rowMid(last)}`)
    for (const one of members) (quiet(one.phase) ? dashed : solid).push(`M${x} ${rowMid(one.row)}H${x + 10}`)
  }

  let lit: React.ReactNode = null
  const color = gaia.stopped ? SAFFRON : gaia.to ? fnOf(gaia.to).color : null
  if (gaia.brokenAtGaia) {
    const y = leadH
    lit = (
      <path
        data-testid="broken"
        d={`M${MIDDLE} ${y}V${y + 6}C${MIDDLE} ${y + 9.5} ${MIDDLE - 1.5} ${y + 11.5} ${MIDDLE - 4.5} ${y + 13.5}`}
        fill="none"
        stroke={SAFFRON}
        strokeWidth="1.5"
        strokeLinecap="round"
      />
    )
  } else if (gaia.to && color) {
    const { col, row } = place(gaia.to)
    const x = COLX[col] + 4
    if (gaia.broken) {
      const y1 = bus + Math.round((rowMid(row) - bus) * 0.45)
      const y2 = y1 + 18
      lit = (
        <path
          data-testid="broken"
          d={`M${MIDDLE} ${leadH}V${bus}H${x}V${y1}C${x} ${y1 + 3.5} ${x - 1.5} ${y1 + 5.5} ${x - 4.5} ${y1 + 7.5}M${x - 4.5} ${y2 - 7.5}C${x - 1.5} ${y2 - 5.5} ${x} ${y2 - 3.5} ${x} ${y2}V${rowMid(row)}H${x + 10}`}
          fill="none"
          stroke={color}
          strokeWidth="1.5"
          strokeLinecap="round"
        />
      )
    } else {
      lit = <path data-testid="lit" d={down(gaia.to)} fill="none" stroke={color} strokeWidth="1.5" />
    }
  }

  const pulses = usePulses(gaia.to, open && !lost, up, down)
  const height = rowTop(2) + 72
  const width = gaia.stopped ? 320 : 240
  return (
    <div className="relative" style={{ width: WIDTH, height }}>
      <svg className="absolute top-0 left-0 overflow-visible" width={WIDTH} height={height} aria-hidden>
        <path d={solid.join('')} fill="none" stroke="#2E3138" />
        <path d={dashed.join('')} fill="none" stroke="#3A3D45" strokeDasharray="3 3" />
        {pulses ? null : lit}
        <circle
          cx={MIDDLE}
          cy={leadH}
          r="3"
          fill="#111216"
          stroke={!pulses && color ? color : '#3A3D45'}
          strokeWidth="1.2"
        />
      </svg>
      <svg className="pointer-events-none absolute top-0 left-0 overflow-visible" width={WIDTH} height={height} aria-hidden>
        {pulses}
      </svg>
      <LeadCard box={leadBox} lead={gaia} width={width} card={card} lost={lost} onAct={onAct} onReply={onReply} />
      {GROUPS.map((name, col) => (
        <span
          key={name}
          className="absolute font-mono text-[10px] leading-3 tracking-[.08em] text-faint"
          style={{ left: COLX[col] + 14, top: bus + 10 }}
        >
          {name}
        </span>
      ))}
      {CREW.map((one) => (
        <CellBox
          key={one.phase}
          phase={one.phase}
          cell={cells[one.phase]}
          model={models[one.phase] ?? ''}
          left={COLX[one.col] + 14}
          top={rowTop(one.row)}
        />
      ))}
    </div>
  )
}

/** The two pulses of a hand-over, while the drawer is open. */
function usePulses(
  to: string | null,
  live: boolean,
  up: (phase: string) => string,
  down: (phase: string) => string,
): React.ReactNode {
  const before = useRef(to)
  const [legs, setLegs] = useState<{ d: string; color: string }[] | null>(null)
  useEffect(() => {
    const from = before.current
    before.current = to
    if (!live || reducedMotion() || !to || !from || from === to) return
    setLegs([
      { d: up(from), color: fnOf(from).color },
      { d: down(to), color: fnOf(to).color },
    ])
    const timer = window.setTimeout(() => setLegs(null), PULSE_MS * 2)
    return () => window.clearTimeout(timer)
    // The paths follow `to`; a new lead height alone is no hand-over.
  }, [to, live])
  if (!legs) return null
  return legs.map((leg, at) => <Pulse key={`${leg.d}-${at}`} d={leg.d} color={leg.color} delay={at * PULSE_MS} />)
}

/** A point runs the line in 600 ms and lights it behind itself. */
function Pulse({ d, color, delay }: { d: string; color: string; delay: number }) {
  const line = useRef<SVGPathElement>(null)
  const dot = useRef<SVGCircleElement>(null)
  useEffect(() => {
    const path = line.current
    if (!path || typeof path.getTotalLength !== 'function') return
    const length = path.getTotalLength()
    path.style.strokeDasharray = `${length}`
    path.style.strokeDashoffset = `${length}`
    let frame = 0
    const start = performance.now() + delay
    const step = (time: number) => {
      const k = Math.min(1, Math.max(0, (time - start) / PULSE_MS))
      const eased = k < 0.5 ? 2 * k * k : 1 - (-2 * k + 2) ** 2 / 2
      const point = path.getPointAtLength(length * eased)
      dot.current?.setAttribute('cx', String(point.x))
      dot.current?.setAttribute('cy', String(point.y))
      dot.current?.setAttribute('opacity', k > 0 ? '1' : '0')
      path.style.strokeDashoffset = `${length * (1 - eased)}`
      if (k < 1) frame = requestAnimationFrame(step)
    }
    frame = requestAnimationFrame(step)
    return () => cancelAnimationFrame(frame)
  }, [delay])
  return (
    <g data-testid="pulse">
      <path ref={line} d={d} fill="none" stroke={color} strokeWidth="1.5" />
      <circle ref={dot} r="3" fill={color} opacity="0" />
    </g>
  )
}

const PILLS: Record<Lead['pill'][0], string> = {
  watch: 'bg-[#18202E] text-[#8DB6DA]',
  needs: 'bg-[#2A2213] text-saffron',
  pr: 'bg-[#1C2416] text-[#9CC164]',
  idle: 'bg-chip text-muted',
  sent: 'bg-[#211C2B] text-[#9A82C9]',
}

function LeadCard({
  box,
  lead: gaia,
  width,
  card,
  lost,
  onAct,
  onReply,
}: {
  box: React.Ref<HTMLDivElement>
  lead: Lead
  width: number
  card: Card
  lost: boolean
  onAct: (action: Action) => void
  onReply: SendReply
}) {
  const [replying, setReplying] = useState(false)
  const border = gaia.stopped ? '#5A4520' : gaia.pill[0] === 'pr' ? '#2E3A24' : '#24262C'
  const retry = card.has_work ? 'Retry' : 'Retry from the start'
  // A reply is the main action of a failed card that takes one; on a spec
  // that waits, approving is.
  const replyFirst = gaia.actions[0] === 'reply' && card.column === 'needs_you'
  return (
    <div
      ref={box}
      className="absolute top-0 flex flex-col gap-2 overflow-hidden rounded-lg border bg-panel px-3 py-[11px]"
      style={{ width: 'max-content', minWidth: width, maxWidth: 320, left: MIDDLE, transform: 'translateX(-50%)', borderColor: border }}
    >
      <div className="flex items-center justify-between">
        <span className="flex items-center gap-2 text-13 leading-4 font-semibold">
          <svg width="14" height="14" viewBox="0 0 14 14" aria-hidden>
            <path d="M1 3H13M1 7H13M1 11H13M4 1V13M10 1V13" fill="none" stroke="var(--color-muted)" />
          </svg>
          Gaia
        </span>
        {gaia.pill[1] && (
          <span className={`rounded px-1.5 font-mono text-[10px] leading-4 ${PILLS[gaia.pill[0]]}`}>{gaia.pill[1]}</span>
        )}
      </div>
      {gaia.main && <span className="text-13 leading-[17px]">{gaia.main}</span>}
      {gaia.report && <span className="truncate font-mono text-12 leading-[14px] text-dim">{gaia.report}</span>}
      {replying ? (
        <div className={`w-[288px] ${lost ? 'pointer-events-none opacity-60' : ''}`}>
          <ReplyBox card={card} onSend={onReply} onCancel={() => setReplying(false)} />
        </div>
      ) : gaia.actions.length > 0 && (
        <div className={`flex items-center gap-1.5 ${lost ? 'pointer-events-none opacity-60' : ''}`}>
          {gaia.actions.includes('release') && <Button onClick={() => onAct('release')}>Release</Button>}
          {gaia.actions.includes('approve') && (
            <Button primary onClick={() => onAct('approve')}>
              Approve spec
            </Button>
          )}
          {gaia.actions.includes('reply') && card.column === 'needs_you' && (
            <Button primary={replyFirst} onClick={() => setReplying(true)}>
              Reply
            </Button>
          )}
          {gaia.actions.includes('retry') && (
            <Button primary={!replyFirst} onClick={() => onAct('retry')}>
              {retry}
            </Button>
          )}
          {gaia.actions.includes('remove') && <Button onClick={() => onAct('remove')}>Remove</Button>}
          {gaia.actions.includes('pull_request') && card.pull_request && (
            <a
              href={card.pull_request}
              target="_blank"
              rel="noreferrer"
              className="inline-flex h-[26px] items-center rounded-md border border-line2 px-2.5 text-12 whitespace-pre text-text"
            >
              Open pull request
            </a>
          )}
          {gaia.actions.includes('reply') && card.column === 'review' && (
            <Button onClick={() => setReplying(true)}>Reply</Button>
          )}
        </div>
      )}
      <Reading card={card} />
    </div>
  )
}

function Button({ primary = false, onClick, children }: { primary?: boolean; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`inline-flex h-[26px] items-center rounded-md border px-2.5 text-12 whitespace-pre ${
        primary ? 'border-saffron bg-saffron font-medium text-ink' : 'border-line2 text-text'
      }`}
    >
      {children}
    </button>
  )
}

/** Mixes a function's colour into the cell's background, for the border of
 *  the one at work. */
function mix(hex: string, amount: number): string {
  const n = parseInt(hex.slice(1), 16)
  const channel = (shift: number) => Math.round(((n >> shift) & 255) * amount + 0x13 * (1 - amount))
  return `rgb(${channel(16)},${channel(8)},${channel(0)})`
}

function CellBox({ phase, cell, model, left, top }: { phase: string; cell: Cell; model: string; left: number; top: number }) {
  const fn = fnOf(phase)
  let background = '#131418'
  let border = '#1E2025'
  let style: 'solid' | 'dashed' = 'solid'
  let name = '#C9CBD1'
  let sub = '#6B6F78'
  let state = '#6B6F78'
  let dotBorder = '#2A2D33'
  let dotFill = 'transparent'
  switch (cell.state) {
    case 'skip':
      background = '#111216'
      border = '#24262C'
      style = 'dashed'
      name = '#6B6F78'
      sub = state = '#4A4D55'
      dotBorder = '#24262C'
      break
    case 'call':
      background = '#111216'
      border = '#3A3D45'
      style = 'dashed'
      dotBorder = '#4A4D55'
      break
    case 'done':
      background = '#15171B'
      name = fn.color
      state = '#C9CBD1'
      dotBorder = dotFill = '#4A4D55'
      break
    case 'work':
      name = fn.color
      state = '#C9CBD1'
      border = mix(fn.color, 0.2)
      dotBorder = dotFill = fn.color
      break
    case 'stop':
      background = '#16181D'
      border = '#5A4520'
      name = fn.color
      state = SAFFRON
      dotBorder = SAFFRON
      break
  }
  return (
    <div
      data-cell={phase}
      data-state={cell.state}
      className="absolute flex h-[72px] w-[117px] flex-col justify-between rounded-lg border p-[9px]"
      style={{ left, top, background, borderColor: border, borderStyle: style }}
    >
      <div className="flex items-center justify-between gap-1.5">
        <span className="text-13 leading-4 font-medium whitespace-pre" style={{ color: name }}>
          {fn.name}
        </span>
        {cell.state === 'work' ? (
          <Breath
            className="block h-1.5 w-1.5 shrink-0 rounded-full border"
            style={{ borderColor: dotBorder, background: dotFill }}
          />
        ) : (
          <span
            className="h-1.5 w-1.5 shrink-0 rounded-full border"
            style={{ borderColor: dotBorder, background: dotFill }}
          />
        )}
      </div>
      <span className="font-mono text-[10px] leading-3 whitespace-pre" style={{ color: sub }}>
        {model ? `${word(phase)} · ${model}` : word(phase)}
      </span>
      <span className="font-mono text-[10px] leading-3 whitespace-pre" style={{ color: state }}>
        {cell.text}
      </span>
    </div>
  )
}
