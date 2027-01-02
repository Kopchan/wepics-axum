import type { SortCombo } from '@/api'

export const getSortCombo = <T extends string>(
  name: T,
  reverse: boolean|null = false,
  special: string|null = null
): SortCombo<T> => ({name, reverse, special})
