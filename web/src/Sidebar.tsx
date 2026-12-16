// The project and the daily ceiling. The saffron number counts the cards
// that wait for the person.

import { ceiling, usd } from './format'

interface Props {
  project: string | null
  needs: number
  spent: number | null
  limit: number | null
}

export function Sidebar({ project, needs, spent, limit }: Props) {
  const hit = spent !== null && limit !== null && spent >= limit
  return (
    <aside className="flex w-[220px] shrink-0 flex-col gap-6 border-r border-line bg-side px-3 pt-4 pb-5">
      <div className="flex h-5 items-center gap-2.5 pl-2 text-14 leading-[18px] font-semibold">
        <Mark />
        Gaia
      </div>
      <nav className="flex flex-col gap-0.5" aria-label="Projects">
        <span className="pb-1.5 pl-2 text-dim">Projects</span>
        {project !== null && (
          <div className="flex h-8 items-center justify-between rounded-md bg-active px-2 text-13 leading-4 font-medium text-text">
            <span>{project}</span>
            {needs > 0 && <span className="font-mono text-12 font-normal text-saffron">{needs}</span>}
          </div>
        )}
      </nav>
      {limit !== null && spent !== null && (
        <div className="mt-auto flex flex-col gap-1 pl-2">
          <span className="text-dim">Daily ceiling</span>
          <span className={`font-mono ${hit ? 'text-text' : 'text-muted'}`}>
            {hit ? `${usd(spent)} / ${ceiling(limit)} · 24 h` : `${ceiling(limit)} / 24 h`}
          </span>
        </div>
      )}
    </aside>
  )
}

/** Three warp threads crossed by the weft. */
function Mark() {
  return (
    <svg width="20" height="20" viewBox="0 0 20 20" aria-hidden>
      <path d="M4 1v18M10 1v18M16 1v18" fill="none" stroke="#5A5F69" strokeWidth="1.5" />
      <path
        d="M1 4h4M7 4h6M15 4h4M1 10h1M5 10h10M18 10h1M1 16h4M7 16h6M15 16h4"
        fill="none"
        stroke="var(--color-text)"
        strokeWidth="1.5"
      />
    </svg>
  )
}
