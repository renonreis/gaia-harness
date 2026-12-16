// Every timing of the panel, from docs/decisions.md, and the switch that
// turns movement off without hiding what it meant.

import { useEffect, useState } from 'react'

export const WALK_MS = 560
export const ENTER_MS = 200
export const CUT_MS = 200
export const LOOSE_MS = 300
export const BREATH_MS = 5000
/** A card opens or closes in place, and the cards below make room. */
export const OPEN_MS = 200

const QUERY = '(prefers-reduced-motion: reduce)'

export function reducedMotion(): boolean {
  return window.matchMedia(QUERY).matches
}

export function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(reducedMotion)
  useEffect(() => {
    const media = window.matchMedia(QUERY)
    const change = () => setReduced(media.matches)
    media.addEventListener('change', change)
    return () => media.removeEventListener('change', change)
  }, [])
  return reduced
}
