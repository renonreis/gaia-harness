// The panel that writes a card down, from scene 09: it drops from New card
// over the board, without a scrim. The card goes to the backlog unless it is
// released at once. gaia serve reads it before storing it: a secret is
// refused with no way around it, and a text that gives the agent orders
// waits for the person to read it and add it anyway.

import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { type Depth, type Refusal, addCard, route } from './api'
import { reducedMotion } from './motion'

const PANEL_MS = 160
const NOTICE_MS = 200
const DEPTHS: (Depth | 'auto')[] = ['auto', 'quick', 'standard', 'deep']

interface Props {
  open: boolean
  onClose: () => void
  onAdded: () => void
}

interface Stop {
  kind: Refusal
  message: string
  /** The excerpt that gives orders, to underline in the text. */
  quote: string | null
  release: boolean
}

export function NewCard({ open, onClose, onAdded }: Props) {
  const [title, setTitle] = useState('')
  const [text, setText] = useState('')
  const [labels, setLabels] = useState<string[]>([])
  const [label, setLabel] = useState('')
  const [depth, setDepth] = useState<Depth | 'auto'>('auto')
  const [routed, setRouted] = useState<string | null>(null)
  const [stop, setStop] = useState<Stop | null>(null)
  const [failure, setFailure] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const titleField = useRef<HTMLInputElement>(null)
  const field = useRef<HTMLTextAreaElement>(null)
  const empty = title.trim() === ''

  useEffect(() => {
    if (!open) return
    const timer = window.setTimeout(() => titleField.current?.focus(), reducedMotion() ? 0 : PANEL_MS)
    return () => window.clearTimeout(timer)
  }, [open])

  // In Auto, the panel shows what the rules would choose, and why.
  useEffect(() => {
    if (!open || depth !== 'auto' || empty) {
      setRouted(null)
      return
    }
    const timer = window.setTimeout(async () => {
      const answer = await route(title, text, labels).catch(() => null)
      if (answer?.ok) setRouted(`${answer.data.depth} · ${answer.data.routed_by}`)
    }, 300)
    return () => window.clearTimeout(timer)
  }, [open, depth, title, text, labels, empty])

  async function add(release: boolean, accepted = false) {
    if (empty || busy) return
    setBusy(true)
    setFailure(null)
    const answer = await addCard({
      title,
      text,
      labels,
      depth: depth === 'auto' ? undefined : depth,
      release,
      accept_flagged: accepted,
    }).catch(() => null)
    setBusy(false)
    if (answer === null) {
      setFailure('Lost the connection to gaia serve.')
      return
    }
    if (answer.ok) {
      setTitle('')
      setText('')
      setLabels([])
      setDepth('auto')
      setStop(null)
      onClose()
      onAdded()
      return
    }
    const refusal = answer.data.refusal
    if (answer.status === 422 && refusal && refusal !== 'empty' && refusal !== 'untitled') {
      const message = sentence(answer.data.error ?? '')
      setStop({ kind: refusal, message, quote: refusal === 'flagged' ? quoted(message) : null, release })
      return
    }
    setFailure(sentence(answer.data.error ?? `gaia serve answered ${answer.status}`))
  }

  // Esc closes and keeps the draft; ⌘↵ adds to the backlog.
  useEffect(() => {
    if (!open) return
    const key = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault()
        onClose()
      } else if (event.key === 'Enter' && (event.metaKey || event.ctrlKey) && !stop) {
        event.preventDefault()
        void add(false)
      }
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  })

  return (
    <div
      role="dialog"
      aria-label="New card"
      aria-hidden={!open}
      className={`absolute top-14 right-6 z-20 flex w-[440px] flex-col gap-3.5 rounded-[10px] border border-line2 bg-panel p-4 shadow-[0_16px_40px_rgba(0,0,0,.5)] transition-[opacity,transform] duration-[160ms] ${
        open ? 'opacity-100' : 'pointer-events-none -translate-y-2 opacity-0'
      }`}
    >
      <div className="flex items-center justify-between text-13 leading-4 font-medium">
        <span>New card</span>
        <span className="font-mono text-12 font-normal text-dim">esc</span>
      </div>
      {stop?.kind === 'flagged' ? (
        <>
          <div className="min-h-[44px] rounded-md border border-line3 bg-field p-3 text-13 leading-[18px] break-words text-soft">
            <Underlined text={title} quote={stop.quote} />
          </div>
          <div className="min-h-28 rounded-md border border-line3 bg-field p-3 text-13 leading-[18px] whitespace-pre-wrap text-soft">
            <Underlined text={text} quote={stop.quote} />
          </div>
        </>
      ) : (
        <>
          <input
            ref={titleField}
            value={title}
            readOnly={stop !== null}
            onChange={(event) => setTitle(event.target.value)}
            placeholder="Title"
            aria-label="Title"
            className="block w-full rounded-md border border-line3 bg-field p-3 text-13 leading-[18px] text-soft outline-none placeholder:text-dim"
          />
          <textarea
            ref={field}
            value={text}
            readOnly={stop !== null}
            onChange={(event) => setText(event.target.value)}
            placeholder="What to do, in plain words."
            aria-label="Description"
            className="block min-h-28 w-full resize-none rounded-md border border-line3 bg-field p-3 text-13 leading-[18px] text-soft outline-none placeholder:text-dim"
          />
        </>
      )}
      {stop && <Notice stop={stop} />}
      {failure && <span className="text-12 leading-[17px] text-muted">{failure}</span>}
      <div className="flex items-center gap-3">
        <span className="w-12 text-muted">Labels</span>
        <span className="flex flex-wrap items-center gap-1.5">
          {labels.map((name) => (
            <button
              key={name}
              type="button"
              title="Remove the label"
              onClick={() => setLabels(labels.filter((other) => other !== name))}
              className="inline-flex h-[22px] items-center rounded bg-chip px-2 font-mono text-12 text-soft"
            >
              {name}
            </button>
          ))}
          <input
            value={label}
            onChange={(event) => setLabel(event.target.value)}
            onKeyDown={(event) => {
              const name = label.trim()
              if (event.key === 'Enter' && name) {
                event.preventDefault()
                if (!labels.includes(name)) setLabels([...labels, name])
                setLabel('')
              }
            }}
            placeholder="Add a label"
            className="w-[120px] bg-transparent text-12 text-soft outline-none placeholder:text-dim"
          />
        </span>
      </div>
      <div className="flex items-center gap-3">
        <span className="w-12 text-muted">Depth</span>
        <span className="flex items-center rounded-md border border-seg bg-field p-0.5">
          {DEPTHS.map((name) => (
            <button
              key={name}
              type="button"
              onClick={() => setDepth(name)}
              className={`h-[22px] rounded px-2.5 text-12 ${depth === name ? 'bg-seg text-text' : 'text-muted'}`}
            >
              {name === 'auto' ? 'Auto' : name}
            </button>
          ))}
        </span>
        <span className="font-mono text-12 whitespace-pre text-dim">
          {depth === 'auto' ? (routed ?? '') : `${depth} · asked`}
        </span>
      </div>
      <div className="flex items-center justify-end gap-2 border-t border-line pt-3.5">
        {stop?.kind === 'flagged' && (
          <Button onClick={() => void add(stop.release, true)} disabled={busy}>
            Add anyway
          </Button>
        )}
        {stop ? (
          <Button
            light
            onClick={() => {
              // Back to where the excerpt is; the title when it is in both
              // or in neither.
              const { quote } = stop
              const inDescription = quote !== null && !find(title, quote) && find(text, quote)
              setStop(null)
              window.setTimeout(() => (inDescription ? field : titleField).current?.focus(), 0)
            }}
          >
            Edit
          </Button>
        ) : (
          <>
            <Button onClick={() => void add(true)} disabled={empty || busy}>
              Add and release
            </Button>
            <Button light onClick={() => void add(false)} disabled={empty || busy}>
              Add to backlog <span className="font-mono text-12 text-dim">⌘↵</span>
            </Button>
          </>
        )}
      </div>
    </div>
  )
}

function Button({
  light = false,
  disabled = false,
  onClick,
  children,
}: {
  light?: boolean
  disabled?: boolean
  onClick: () => void
  children: React.ReactNode
}) {
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      className={`inline-flex h-7 items-center gap-2 rounded-md px-3 text-12 whitespace-pre disabled:cursor-default disabled:opacity-40 ${
        light ? 'bg-text font-medium text-bg' : 'border border-line2 text-soft'
      }`}
    >
      {children}
    </button>
  )
}

/** Why the card was stopped, entering in 200 ms. */
function Notice({ stop }: { stop: Stop }) {
  const box = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const node = box.current
    if (!node || reducedMotion()) return
    const height = node.offsetHeight
    node.animate(
      [
        { height: '0px', opacity: 0, overflow: 'hidden' },
        { height: `${height}px`, opacity: 1, overflow: 'hidden' },
      ],
      { duration: NOTICE_MS, easing: 'ease-out' },
    )
  }, [])
  return (
    <div ref={box} role="alert" className="flex flex-col gap-1.5 border-l-2 border-saffron pl-3">
      <span className="text-13 leading-[18px] text-text">
        <Quoted message={stop.message} />
      </span>
      {stop.kind === 'flagged' && (
        <span className="text-12 leading-[17px] text-muted">
          A card can come from someone else's issue. Read it before adding it.
        </span>
      )}
    </div>
  )
}

/** The finding, with what it quotes in mono. */
function Quoted({ message }: { message: string }) {
  const at = message.search(/: "/)
  if (at < 0) return <>{message}</>
  // The quote ends at the next mark that is not escaped.
  let close = at + 3
  while (close < message.length && message[close] !== '"') close += message[close] === '\\' ? 2 : 1
  return (
    <>
      {message.slice(0, at + 2)}
      <code className="font-mono text-12 text-soft">{message.slice(at + 2, close + 1)}</code>
      {message.slice(close + 1)}
    </>
  )
}

/** The text with the excerpt that gives orders underlined in saffron. */
function Underlined({ text, quote }: { text: string; quote: string | null }) {
  const found = quote ? find(text, quote) : null
  if (!found) return <>{text}</>
  return (
    <>
      {text.slice(0, found.start)}
      <u className="decoration-saffron underline-offset-2">{text.slice(found.start, found.end)}</u>
      {text.slice(found.end)}
    </>
  )
}

/** What gaia serve said, as a sentence. */
export function sentence(error: string): string {
  const said = error.replace(/^the card was refused: /, '').trim()
  const capital = said.charAt(0).toUpperCase() + said.slice(1)
  return /[.!?]$/.test(capital) ? capital : `${capital}.`
}

/** The first excerpt the guard quotes. Findings are joined with "; ", and
 *  each quote is written as Rust writes a string, escapes included. */
export function quoted(message: string): string | null {
  const match = message.match(/: "((?:[^"\\]|\\.)*)"/)
  return match ? match[1].replace(/\\(["\\])/g, '$1') : null
}

/** Where `quote` is in `text`. The guard joins its words with one space, so
 *  any run of space between them matches. */
export function find(text: string, quote: string): { start: number; end: number } | null {
  const words = quote.split(' ').filter(Boolean)
  if (words.length === 0) return null
  const pattern = words.map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('\\s+')
  const match = new RegExp(pattern).exec(text)
  return match ? { start: match.index, end: match.index + match[0].length } : null
}
