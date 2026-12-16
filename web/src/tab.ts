// Outside the board, the only sign that something waits for the person:
// the number in the tab and the saffron end on the favicon. No sound and no
// notification.

import { useEffect } from 'react'

const WARP = '#8C909A'
const SAFFRON = '#E9B44C'

export function favicon(waiting: boolean): string {
  const end = waiting
    ? `<path d="M10 10.5V15.5" fill="none" stroke="${SAFFRON}" stroke-width="1.6" stroke-linecap="round"/>`
    : ''
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16">` +
    `<rect x="2" y="2" width="12" height="12" rx="2" fill="none" stroke="${WARP}"/>` +
    `<path d="M2 6H6M8 6H14M2 10H10M12 10H14M6 2V14M10 2V8M10 10V14" fill="none" stroke="${WARP}"/>` +
    end +
    `</svg>`
  return `data:image/svg+xml,${encodeURIComponent(svg)}`
}

export function title(project: string | null, waiting: number): string {
  const name = project ? `Gaia · ${project}` : 'Gaia'
  return waiting > 0 ? `(${waiting}) ${name}` : name
}

export function useTabSignal(project: string | null, waiting: number) {
  useEffect(() => {
    document.title = title(project, waiting)
    let link = document.querySelector<HTMLLinkElement>('link[rel="icon"]')
    if (!link) {
      link = document.createElement('link')
      link.rel = 'icon'
      document.head.appendChild(link)
    }
    link.href = favicon(waiting > 0)
  }, [project, waiting])
}
