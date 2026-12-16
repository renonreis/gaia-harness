// What the tests of the page give for the configuration: Gaia's defaults.

import type { Limits } from './api'

export const LIMITS: Limits = {
  max_attempts: 3,
  timeout_minutes: 45,
  review_rounds: 1,
  ceilings: { quick: 1, standard: 2, deep: 3.5 },
  models: {
    scope: 'opus',
    audit: 'sonnet',
    architect: 'opus',
    develop: 'sonnet',
    check_verify: 'sonnet',
    check_review: 'opus',
    debug: 'sonnet',
    test: 'sonnet',
    document: 'haiku',
    sync: 'haiku',
  },
}
