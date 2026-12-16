// The panel: the board of one repository, read from `gaia serve` every few
// seconds. It only reads; what to do with a card is still done in the
// terminal.

import { useEffect, useRef, useState } from 'react'
import { type Board as BoardData, fetchBoard } from './api'
import { Board } from './Board'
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

  useEffect(() => {
    let stopped = false
    let timer = 0
    const controller = new AbortController()
    const read = async () => {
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
      if (!stopped) timer = window.setTimeout(read, EVERY_MS)
    }
    read()
    return () => {
      stopped = true
      controller.abort()
      window.clearTimeout(timer)
    }
  }, [])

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
      <main className="flex min-w-0 flex-1 flex-col">
        <header className="flex h-[52px] shrink-0 items-center border-b border-line px-6">
          <span className="text-14 leading-[18px] font-medium">{board?.project ?? ''}</span>
          {board && (
            <span className="ml-2.5 text-13 leading-4 text-muted">
              {board.cards.length} card{board.cards.length === 1 ? '' : 's'}
            </span>
          )}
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
            <Empty />
          ) : (
            <Board board={board} animate={!lost && !back.current} />
          )}
        </div>
      </main>
    </div>
  )
}
