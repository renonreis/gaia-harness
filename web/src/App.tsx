// The panel: the board of one repository, read from `gaia serve` every few
// seconds and at once after the page writes. A card is written down here,
// released from the backlog, retried and removed.

import { useCallback, useEffect, useRef, useState } from 'react'
import { approve, type Board as BoardData, fetchBoard, release, remove, reply, retry } from './api'
import { Board } from './Board'
import { Drawer } from './Drawer'
import { NewCard } from './NewCard'
import type { Action } from './steps'
import { Sidebar } from './Sidebar'
import { Empty, Loading } from './States'
import { useTabSignal } from './tab'
import { ceiling, clock, usd } from './format'

const EVERY_MS = 2000

interface Seen {
  board: BoardData
  at: number
}

export function App() {
  const [seen, setSeen] = useState<Seen | null>(null)
  const [lost, setLost] = useState(false)
  const lostNow = useRef(false)
  // After a loss, the first data updates the board without moving it.
  const back = useRef(false)
  const refresh = useRef(() => {})
  const [writing, setWriting] = useState(false)
  // The card whose drawer is open, and the last one, kept while it closes.
  const [details, setDetails] = useState<{ id: number; open: boolean } | null>(null)
  const closeDetails = useCallback(() => setDetails((was) => (was ? { ...was, open: false } : was)), [])

  useEffect(() => {
    let stopped = false
    let timer = 0
    let reading = false
    let again = false
    const controller = new AbortController()
    const read = async () => {
      reading = true
      try {
        const board = await fetchBoard(controller.signal)
        if (stopped) return
        back.current = lostNow.current
        lostNow.current = false
        setSeen({ board, at: Date.now() })
        setLost(false)
      } catch {
        if (stopped) return
        lostNow.current = true
        setLost(true)
      }
      reading = false
      if (stopped) return
      if (again) {
        again = false
        void read()
      } else {
        timer = window.setTimeout(read, EVERY_MS)
      }
    }
    // After a write, the board is read at once instead of at the next tick.
    refresh.current = () => {
      if (reading) {
        again = true
        return
      }
      window.clearTimeout(timer)
      void read()
    }
    void read()
    return () => {
      stopped = true
      controller.abort()
      window.clearTimeout(timer)
    }
  }, [])

  // N opens the panel, unless the person is typing somewhere.
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() !== 'n' || event.metaKey || event.ctrlKey || event.altKey) return
      const target = event.target
      if (target instanceof Element && target.closest('input, textarea, select, [contenteditable="true"]')) return
      if (document.querySelector('aside[role="dialog"][aria-hidden="false"]')) return
      event.preventDefault()
      setWriting(true)
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [])

  // A refusal of the store needs no word: the board read again shows where
  // the card is.
  const act = async (id: number, action: Action) => {
    const write = { release, retry, remove, approve }[action as 'release' | 'retry' | 'remove' | 'approve']
    if (!write) return
    await write(id).catch(() => null)
    refresh.current()
  }

  // A refused reply is told in its field, which keeps the words.
  const answer = async (id: number, text: string, acceptFlagged: boolean) => {
    const sent = await reply(id, text, acceptFlagged).catch(() => null)
    if (sent?.ok) refresh.current()
    return sent
  }

  const board = seen?.board ?? null
  const needs = board ? board.cards.filter((card) => card.column === 'needs_you').length : 0
  useTabSignal(board?.project ?? null, needs)

  const hit = board !== null && board.spent_usd >= board.ceiling_usd
  let line: React.ReactNode = null
  if (lost) {
    line = (
      <>
        Lost the connection to gaia serve. Trying again.
        {seen && <span className="font-mono text-dim">{clock(seen.at)}</span>}
      </>
    )
  } else if (hit && board) {
    line = (
      <>
        The daily ceiling of {ceiling(board.ceiling_usd)} is reached. Running cards will finish; the queue waits.
        <span className="font-mono text-dim">{usd(board.spent_usd)}</span>
      </>
    )
  }

  return (
    <div className="flex h-full min-w-0 overflow-hidden">
      <Sidebar project={board?.project ?? null} needs={needs} spent={board?.spent_usd ?? null} limit={board?.ceiling_usd ?? null} />
      <main className="relative flex min-w-0 flex-1 flex-col">
        <header className="flex h-[52px] shrink-0 items-center justify-between border-b border-line px-6">
          <span>
            <span className="text-14 leading-[18px] font-medium">{board?.project ?? ''}</span>
            {board && (
              <span className="ml-2.5 text-13 leading-4 text-muted">
                {board.cards.length} card{board.cards.length === 1 ? '' : 's'}
              </span>
            )}
          </span>
          <NewCardButton pressed={writing} onClick={() => setWriting(!writing)} />
        </header>
        <div
          role="status"
          className={`flex shrink-0 items-center gap-2.5 overflow-hidden bg-strip px-6 whitespace-pre text-soft transition-[height] duration-200 ease-out ${
            line ? 'h-9 border-b border-line' : 'h-0'
          }`}
        >
          {line}
        </div>
        <div className={`flex min-h-0 flex-1 flex-col transition-opacity duration-[400ms] ${lost && board ? 'lost pointer-events-none opacity-60' : ''}`}>
          {board === null ? (
            <Loading />
          ) : board.cards.length === 0 ? (
            <Empty>
              <NewCardButton pressed={writing} onClick={() => setWriting(true)} />
            </Empty>
          ) : (
            <Board
              board={board}
              animate={!lost && !back.current}
              onAct={act}
              onReply={answer}
              onDetails={(id) => setDetails({ id, open: true })}
              keys={!writing && !details?.open}
            />
          )}
        </div>
        <NewCard open={writing} onClose={() => setWriting(false)} onAdded={() => refresh.current()} />
        {board && (
          <Drawer
            card={board.cards.find((card) => card.id === details?.id) ?? null}
            open={details?.open === true && board.cards.some((card) => card.id === details.id)}
            limits={board.limits}
            ceilingHit={hit}
            lost={lost}
            onClose={closeDetails}
            onAct={act}
            onReply={answer}
          />
        )}
      </main>
    </div>
  )
}

function NewCardButton({ pressed, onClick }: { pressed: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-expanded={pressed}
      onClick={onClick}
      className={`inline-flex h-7 items-center gap-2 rounded-md border border-line2 px-3 text-13 leading-4 text-text ${
        pressed ? 'bg-chip' : ''
      }`}
    >
      New card <span className="font-mono text-12 text-muted">N</span>
    </button>
  )
}
