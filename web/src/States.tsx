// What the board shows before it has cards to show: an outline per column
// while the data comes, and the raw warp when there are no cards yet.

import { COLUMNS, ColumnHead } from './Board'

/** The same outline in every column, so it says nothing about how many
 *  cards there are. */
export function Loading() {
  return (
    <div className="flex flex-1 items-start gap-3 overflow-auto px-6 pt-5 pb-6" aria-busy>
      {COLUMNS.map((column) => (
        <section key={column.key} className="flex w-[185px] shrink-0 flex-col gap-2" aria-label={column.name}>
          <ColumnHead name={column.name} count={null} needs={false} />
          <div className="flex flex-col gap-2.5 rounded-lg border border-line p-3">
            <span className="h-2 w-[120px] rounded-[2px] bg-outline" />
            <span className="h-1.5 w-[150px] max-w-full rounded-[2px] bg-outline2" />
            <span className="h-1.5 w-24 rounded-[2px] bg-outline2" />
            <div className="relative mt-2.5 h-0.5 overflow-hidden">
              <span className="absolute inset-x-0 top-0 h-px bg-line" />
              <span className="crossing absolute top-0 h-0.5 w-7 bg-faint" />
            </div>
          </div>
        </section>
      ))}
    </div>
  )
}

export function Empty({ children }: { children?: React.ReactNode }) {
  return (
    <div className="relative flex-1">
      <div className="flex items-start gap-3 px-6 pt-5 pb-6">
        {COLUMNS.map((column) => (
          <section key={column.key} className="w-[185px] shrink-0" aria-label={column.name}>
            <ColumnHead name={column.name} count={0} needs={column.key === 'needs_you'} />
          </section>
        ))}
      </div>
      <div className="absolute inset-x-0 top-[250px] flex flex-col items-center gap-4">
        <svg width="64" height="36" viewBox="0 0 64 36" aria-hidden>
          <path
            d="M4.5 0v36M12.5 0v36M20.5 0v36M28.5 0v36M36.5 0v36M44.5 0v36M52.5 0v36M60.5 0v36"
            stroke="var(--color-warp)"
          />
        </svg>
        <span className="text-14 font-medium text-soft">No cards yet.</span>
        {children}
      </div>
    </div>
  )
}
