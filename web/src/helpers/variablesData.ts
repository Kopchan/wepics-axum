import { isProxy, isReactive, isRef, toRaw } from 'vue'

export const isPlainObject = (value: unknown): value is Record<string, unknown> => {
  return (
    typeof value === 'object' &&
    value !== null &&
    !Array.isArray(value) &&
    !(value instanceof Date)
  )
}

export const deepToRaw = <T>(sourceObj: T): T =>{
  const objectIterator = (input: unknown): unknown => {
    if (Array.isArray(input)) {
      return input.map((item) => objectIterator(item))
    }

    if (isRef(input) || isReactive(input) || isProxy(input)) {
      return objectIterator(toRaw(input))
    }

    if (isPlainObject(input)) {
      const result: Record<string, unknown> = {}
      for (const key of Object.keys(input)) {
        result[key] = objectIterator(input[key])
      }
      return result
    }

    return input
  }

  return objectIterator(sourceObj) as T
}
