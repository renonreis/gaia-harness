// The functions of the loom: who does each phase, and the colour of their
// thread. Poseidon has one colour for verify and review.

export interface Fn {
  name: string
  color: string
}

const FUNCTIONS: Record<string, Fn> = {
  scope: { name: 'Demeter', color: '#CBBE8A' },
  audit: { name: 'Aether', color: '#8DB6DA' },
  architect: { name: 'Minerva', color: '#5FB0A6' },
  develop: { name: 'Hephaestus', color: '#DD8455' },
  test: { name: 'Artemis', color: '#C5CAD3' },
  debug: { name: 'Hades', color: '#9A82C9' },
  check_verify: { name: 'Poseidon', color: '#5C8BD6' },
  check_review: { name: 'Poseidon', color: '#5C8BD6' },
  document: { name: 'Apollo', color: '#9CC164' },
  sync: { name: 'Eileithyia', color: '#D99AA6' },
}

/** A phase this page does not know yet keeps its own name, in grey. */
export function fnOf(phase: string): Fn {
  return FUNCTIONS[phase] ?? { name: phase, color: '#8C909A' }
}

export const ALL_COLORS = Object.values(FUNCTIONS).map((fn) => fn.color)
