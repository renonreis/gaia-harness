// Numbers as the cards show them, always in Geist Mono.

export function duration(secs: number): string {
  const s = Math.round(secs)
  if (s < 60) return `${s}s`
  return `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, '0')}s`
}

export function usd(value: number): string {
  return `$${value.toFixed(2)}`
}

/** A ceiling is shown without cents when it has none. */
export function ceiling(value: number): string {
  return Number.isInteger(value) ? `$${value}` : usd(value)
}

export function clock(ms: number): string {
  const at = new Date(ms)
  return `${String(at.getHours()).padStart(2, '0')}:${String(at.getMinutes()).padStart(2, '0')}`
}
