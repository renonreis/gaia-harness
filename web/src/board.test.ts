import { describe, expect, it } from 'vitest'
import { COLUMNS } from './Board'
import { duration, usd, ceiling } from './format'

describe('the board', () => {
  it('has the six columns in their order', () => {
    expect(COLUMNS.map((column) => column.name)).toEqual([
      'Backlog',
      'Queue',
      'Needs you',
      'Running',
      'Review',
      'Done',
    ])
  })

  it('writes time and money as the cards show them', () => {
    expect(duration(46)).toBe('46s')
    expect(duration(333)).toBe('5m 33s')
    expect(usd(2.02)).toBe('$2.02')
    expect(ceiling(20)).toBe('$20')
    expect(ceiling(12.5)).toBe('$12.50')
  })
})
