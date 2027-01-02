import { STORAGE_PREFIX } from '@/config'
import { watchDebounced } from '@vueuse/core'
import { reactive } from 'vue'

/** Return a localStorage key with a safe namespace to avoid conflicts with other sites on the domain */
const getTrueKey = (key: string): string => `${STORAGE_PREFIX}:${key}`

/** Read from localStorage with a safe object return */
const readStorage = <T extends object>(key: string): T => {
  try   { return JSON.parse(localStorage.getItem(getTrueKey(key)) ?? '') || {} }
  catch { return {} as T }
}

/** Wrapper over localStorage to return and save a reactive object automatically */
export const storageWrapper = <T extends object = Record<string, unknown>>(key = 'data'): T => {
  const dataStorage = reactive(readStorage<T>(key)) as T

  watchDebounced(
    () => dataStorage,
    () => {
      localStorage.setItem(getTrueKey(key), JSON.stringify(dataStorage))
    },
    { deep: true, debounce: 250 }
  )

  return dataStorage
}

export default storageWrapper
