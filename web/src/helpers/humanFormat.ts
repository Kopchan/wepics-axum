export const humanNumber = (number: number, units: readonly string[]): string => {
  const pow = Math.min(
    Math.floor((number > 0 ? Math.log(number) : 0) / Math.log(1000)),
    units.length - 1
  )

  const value = number / Math.pow(1000, pow)

  let formatted
  if (value % 1 === 0) {
    formatted = value.toFixed(0)
  } else {
    const precision = 3 - Math.floor(Math.log10(value) + 1)
    formatted = value.toFixed(Math.max(0, precision))
  }

  return `${formatted}${units[pow]}`
}

export const countUnits = ['', 'K', 'M', 'B', 'T', 'Q']
export const SI_Units   = [' ', ' K', ' M', ' G', ' T', ' P']

export const humanCount = (number: number): string => humanNumber(number, countUnits)
export const humanSI    = (number: number): string => humanNumber(number, SI_Units)


export const numberWithSpaces = (num: number): string => {
  return num.toString().replace(/\B(?=(\d{3})+(?!\d))/g, ' ')
}


export const bytesUnits = [' B', ' KB', ' MB', ' GB', ' TB', ' PB']

export const humanFileSizeLegacy = (bytes: number): string => {
  const i = bytes == 0 ? 0 : Math.floor(Math.log(bytes) / Math.log(1024))
  return Number((bytes / Math.pow(1024, i)).toFixed(2)) + ' ' + bytesUnits[i]
}

export const humanFileSize = (bytes: number): string => {
  let suffixIndex = 0
  let count = bytes

  while (count >= 1000 && suffixIndex < bytesUnits.length - 1) {
    count /= 1024
    suffixIndex++
  }

  let formatted
  if (count >= 100 || suffixIndex === 0) {
    formatted = count.toFixed(0)
  } else if (count >= 10) {
    formatted = count.toFixed(1)
  } else {
    formatted = count.toFixed(2)
  }

  return `${formatted}${bytesUnits[suffixIndex]}`
}


export const humanDate = (dateString: string | number | Date): string => {
  const date = new Date(dateString)
  const year = date.getFullYear()
  const month = String(date.getMonth() + 1).padStart(2, '0')
  const day = String(date.getDate()).padStart(2, '0')
  return `${year}-${month}-${day}`
}


export const humanDurationLegacy = (seconds: number): string => {
  const ms    = Math.floor(seconds * 1000 % 1000)
  seconds     = Math.floor(seconds)
  const hrs   = Math.floor(seconds / 3600)
  const mins  = Math.floor((seconds % 3600) / 60)
  const secs  = seconds % 60

  const pad = (num: number, size = 2): string => String(num).padStart(size, '0')

  return (hrs  > 0 ? (pad(hrs) +'h:') : '')
       + (mins > 0 ? (pad(mins) +'m:') : '')
       + ((hrs < 1 && secs !== 0) ? (pad(secs) +'s') : '')
       + ((mins < 1 && ms !== 0) ? ('.'+ pad(ms, 3) +'ms') : '')
}


export const humanDuration = (
  seconds: number | string,
  padFirstPart = false,
): string => {
  const totalSeconds = Number(seconds)

  if (!Number.isFinite(totalSeconds)) {
    return '0s'
  }

  const absoluteMilliseconds = Math.round(Math.abs(totalSeconds) * 1000)

  // If the duration is less than a second, show only milliseconds.
  if (absoluteMilliseconds < 1000) {
    const result = `${absoluteMilliseconds}ms`
    return totalSeconds < 0 ? `-${result}` : result
  }

  const absSeconds = Math.floor(absoluteMilliseconds / 1000)

  const days = Math.floor(absSeconds / 86400)
  const hours = Math.floor((absSeconds % 86400) / 3600)
  const minutes = Math.floor((absSeconds % 3600) / 60)
  const secs = absSeconds % 60

  const units = [
    { value: days, suffix: 'd' },
    { value: hours, suffix: 'h' },
    { value: minutes, suffix: 'm' },
    { value: secs, suffix: 's' },
  ]

  const firstIndex = units.findIndex(({ value }) => value > 0)
  const startIndex = firstIndex === -1 ? units.length - 1 : firstIndex

  // If the first part is larger than seconds, always show the next one,
  // even when its value is zero.
  const selectedUnits =
    startIndex < units.length - 1
      ? units.slice(startIndex, startIndex + 2)
      : units.slice(startIndex, startIndex + 1)

  const result = selectedUnits
    .map(({ value, suffix }, index) => {
      const shouldPad = index > 0 || padFirstPart
      const formattedValue =
        suffix === 'd' || !shouldPad
          ? value.toString()
          : value.toString().padStart(2, '0')

      return `${formattedValue}${suffix}`
    })
    .join(':')

  return totalSeconds < 0 ? `-${result}` : result
}
