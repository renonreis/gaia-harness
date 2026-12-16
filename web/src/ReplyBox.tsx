// The field a person answers a stopped card in, from scene 03: it takes the
// place of the actions, with a dark saffron border, and enters in 200 ms.
// The button says only Send; the line under it says who Gaia passes the
// answer to, because Gaia decides that.

import { useLayoutEffect, useRef, useState } from 'react'
import { type Answer, type Card, type Refusal, textOf } from './api'
import { fnOf } from './functions'
import { ENTER_MS, reducedMotion } from './motion'
import { sentence } from './NewCard'

/** Sends a reply; resolves to what gaia serve answered. */
export type SendReply = (
  id: number,
  text: string,
  acceptFlagged: boolean,
) => Promise<Answer<{ refusal?: Refusal }> | null>

export const REPLY_BORDER = '#5A4520'

export function ReplyBox({ card, onSend, onCancel }: { card: Card; onSend: SendReply; onCancel: () => void }) {
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  const [stop, setStop] = useState<{ message: string; flagged: boolean } | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const field = useRef<HTMLTextAreaElement>(null)

  useLayoutEffect(() => {
    field.current?.focus()
    const node = box.current
    if (!node || reducedMotion()) return
    node.animate([{ opacity: 0 }, { opacity: 1 }], { duration: ENTER_MS, easing: 'ease-out' })
  }, [])

  const send = async (acceptFlagged: boolean) => {
    if (!text.trim() || busy) return
    setBusy(true)
    const answer = await onSend(card.id, text, acceptFlagged)
    setBusy(false)
    if (answer === null) {
      setStop({ message: 'Lost the connection to gaia serve.', flagged: false })
      return
    }
    if (answer.ok) return
    const message = answer.data.error ?? `gaia serve answered ${answer.status}.`
    setStop({ message: sentence(message), flagged: answer.data.refusal === 'flagged' })
  }

  const to = card.reply_to ? fnOf(card.reply_to).name : null
  return (
    <div ref={box} data-reply className="flex flex-col gap-2">
      <textarea
        ref={field}
        value={text}
        rows={4}
        aria-label="Reply"
        placeholder="What should change? Gaia passes it on as you write it."
        onChange={(event) => {
          setText(event.target.value)
          setStop(null)
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape') {
            // The board's Esc would close the card under the field.
            event.stopPropagation()
            onCancel()
          }
          if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
            event.preventDefault()
            void send(false)
          }
        }}
        className="w-full resize-none rounded-md border bg-field px-2.5 py-2 text-13 leading-[18px] text-text outline-none placeholder:text-dim"
        style={{ borderColor: REPLY_BORDER }}
      />
      {stop && (
        <span role="alert" className="text-12 leading-[17px] text-soft">
          {stop.message}
        </span>
      )}
      <div className="flex items-center gap-1.5">
        <button
          type="button"
          disabled={!text.trim() || busy}
          onClick={() => void send(false)}
          className="inline-flex h-[26px] items-center rounded-md border border-saffron bg-saffron px-2.5 text-12 font-medium whitespace-pre text-ink disabled:opacity-40"
        >
          Send
        </button>
        {stop?.flagged && (
          <button
            type="button"
            disabled={busy}
            onClick={() => void send(true)}
            className="inline-flex h-[26px] items-center rounded-md border border-line2 px-2.5 text-12 whitespace-pre text-text"
          >
            Send anyway
          </button>
        )}
        <button
          type="button"
          onClick={onCancel}
          className="inline-flex h-[26px] items-center rounded-md border border-line2 px-2.5 text-12 whitespace-pre text-text"
        >
          Cancel
        </button>
      </div>
      {to && <span className="font-mono text-12 text-dim">↪ Gaia passes it to {to}</span>}
      <span className="font-mono text-12 text-dim">⌘↵ send · Esc cancel</span>
    </div>
  )
}

/** "Read the spec", "Read the review" and "Open the run log", each in a tab of
 *  its own, for those the card has. */
export function Reading({ card, only }: { card: Card; only?: 'spec' }) {
  const links: [boolean, 'spec' | 'review' | 'log', string][] = [
    [card.has_spec, 'spec', 'Read the spec'],
    [card.has_review && only === undefined, 'review', 'Read the review'],
    [card.has_log && only === undefined, 'log', 'Open the run log'],
  ]
  const shown = links.filter(([has]) => has)
  if (shown.length === 0) return null
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-12">
      {shown.map(([, which, name]) => (
        <a
          key={which}
          href={textOf(card.id, which)}
          target="_blank"
          rel="noreferrer"
          className="whitespace-pre text-soft underline decoration-faint underline-offset-3"
        >
          {name}
        </a>
      ))}
    </div>
  )
}
