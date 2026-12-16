// The rules of docs/decisions.md that a test can hold.

import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { ALL_COLORS } from './functions'
import { favicon, title } from './tab'

const here = new URL('.', import.meta.url).pathname
const sources = readdirSync(here)
  .filter((name) => /\.(tsx?|css)$/.test(name) && !/\.test\.tsx?$/.test(name))
  .map((name) => ({ name, text: readFileSync(join(here, name), 'utf8') }))

function hsl(hex: string): [number, number, number] {
  const [r, g, b] = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16) / 255)
  const max = Math.max(r, g, b)
  const min = Math.min(r, g, b)
  const l = (max + min) / 2
  if (max === min) return [0, 0, l]
  const d = max - min
  const s = d / (1 - Math.abs(2 * l - 1))
  const h = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4
  return [(h * 60 + 360) % 360, s, l]
}

describe('the identity', () => {
  it('has no red: a failure is a broken thread and a sentence', () => {
    const colors = sources.flatMap(({ text }) => text.match(/#[0-9a-fA-F]{6}\b/g) ?? [])
    for (const color of [...colors, ...ALL_COLORS]) {
      const [h, s, l] = hsl(color)
      const red = (h < 15 || h > 345) && s >= 0.5 && l > 0.25 && l < 0.65
      expect(red, `${color} reads as red`).toBe(false)
    }
  })

  it('keeps saffron for the turn of the person', () => {
    // The thread ends, the stop's call to act, the count that waits, the tab,
    // the notice of a card that gives orders, with the excerpt it quotes,
    // Gaia's border, pill and broken line in the drawer of a stopped card, and
    // the field and the Send of a reply.
    const allowed = ['index.css', 'Band.tsx', 'Card.tsx', 'Drawer.tsx', 'NewCard.tsx', 'ReplyBox.tsx', 'Sidebar.tsx', 'tab.ts']
    const using = sources
      .filter(({ text }) => /saffron|#e9b44c/i.test(text))
      .map(({ name }) => name)
    for (const name of using) expect(allowed).toContain(name)
  })

  it('loads nothing from another host, so it opens offline', () => {
    for (const { name, text } of sources) {
      expect(text, name).not.toMatch(/https?:\/\/(?!www\.w3\.org\/2000\/svg)/)
    }
  })
})

describe('the tab', () => {
  it('counts the cards that wait for the person', () => {
    expect(title('textkit', 0)).toBe('Gaia · textkit')
    expect(title('textkit', 2)).toBe('(2) Gaia · textkit')
  })

  it('shows the saffron end on the favicon only when something waits', () => {
    expect(decodeURIComponent(favicon(false))).not.toContain('#E9B44C')
    expect(decodeURIComponent(favicon(true))).toContain('#E9B44C')
  })
})
