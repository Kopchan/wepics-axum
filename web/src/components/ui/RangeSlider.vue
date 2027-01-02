<script setup lang="ts">
import { computed } from 'vue'

const props = withDefaults(defineProps<{
  min?: number
  max: number
  step?: number
  /** The value at `max` means "no upper bound" in the filter. */
  maxIsInfinity?: boolean
  format?: (value: number) => string
  /** Map slider positions logarithmically between logMin and max. */
  log?: boolean
  logMin?: number
  /** >1 makes the log curve slightly more linear; 1 is pure log. */
  logCurve?: number
}>(), {
  min: 0,
  step: 1,
  maxIsInfinity: true,
  format: (value: number) => String(value),
  log: false,
  logMin: 1,
  logCurve: 1,
})

const low = defineModel<number>('low', { required: true })
const high = defineModel<number>('high', { required: true })

const clamp = (value: number) => Math.min(props.max, Math.max(props.min, value))
const isLog = computed(() => props.log && props.logMin > 0 && props.max > props.logMin)
const positionOf = (value: number) => {
  if (!isLog.value) return clamp(value)
  if (value <= 0) return 0
  const normalized = Math.log(clamp(value) / props.logMin)
    / Math.log(props.max / props.logMin)
  return Math.pow(Math.max(0, Math.min(1, normalized)), props.logCurve) * 1000
}
const valueOfPosition = (position: number, isLow: boolean) => {
  if (!isLog.value) return clamp(position)
  if (isLow && position <= 10) return 0
  const normalized = Math.max(0, Math.min(1000, position)) / 1000
  const logPosition = Math.pow(normalized, 1 / props.logCurve)
  return clamp(props.logMin * Math.pow(props.max / props.logMin, logPosition))
}
const percent = (value: number) =>
  isLog.value
    ? `${positionOf(value) / 10}%`
    : `${((clamp(value) - props.min) / (props.max - props.min || 1)) * 100}%`

const lowPercent = computed(() => percent(low.value))
const highPercent = computed(() => percent(high.value))
const lowLabel = computed(() => props.format(clamp(low.value)))
const highLabel = computed(() =>
  props.maxIsInfinity && high.value >= props.max
    ? '∞'
    : props.format(clamp(high.value))
)

const updateLow = (event: Event) => {
  const position = Number((event.target as HTMLInputElement).value)
  const value = valueOfPosition(position, true)
  low.value = Math.min(value, high.value)
}

const updateHigh = (event: Event) => {
  const position = Number((event.target as HTMLInputElement).value)
  const value = valueOfPosition(position, false)
  high.value = Math.max(value, low.value)
}
</script>

<template>
  <div class="range">
    <div class="track"/>
    <div class="fill"
      :style="{ left: lowPercent, right: `calc(100% - ${highPercent})` }"
    />
    <input
      type="range"
      :min="isLog ? 0 : min"
      :max="isLog ? 1000 : max"
      :step="isLog ? 1 : step"
      :value="positionOf(low)"
      aria-label="Minimum"
      @input="updateLow"
    />
    <input
      type="range"
      :min="isLog ? 0 : min"
      :max="isLog ? 1000 : max"
      :step="isLog ? 1 : step"
      :value="positionOf(high)"
      aria-label="Maximum"
      @input="updateHigh"
    />
    <div class="values">
      <span>{{ lowLabel }}</span>
      <span>{{ highLabel }}</span>
    </div>
  </div>
</template>

<style lang="scss" scoped>
.range {
  position: relative;
  height: 32px;
  padding-top: 2px;
}
.track,
.fill {
  position: absolute;
  top: 7px;
  height: 6px;
  border-radius: 3px;
  pointer-events: none;
}
.track {
  left: 0;
  right: 0;
  background-color: var(--c-b0a);
}
.fill {
  background-color: var(--c-t0);
}
input[type="range"] {
  position: absolute;
  top: 0;
  left: 0;
  width: 100%;
  height: 20px;
  margin: 0;
  background: transparent;
  pointer-events: none;
  appearance: none;
  z-index: 2;
  &::-webkit-slider-runnable-track {
    height: 6px;
    background: transparent;
  }
  &::-moz-range-track {
    height: 6px;
    background: transparent;
  }
  &::-webkit-slider-thumb {
    pointer-events: auto;
    appearance: none;
    width: 16px;
    height: 16px;
    margin-top: -5px;
    border: none;
    outline: none;
    box-shadow: none;
    border-radius: 50%;
    background-color: var(--c-t0);
    cursor: pointer;
  }
  &::-moz-range-thumb {
    pointer-events: auto;
    appearance: none;
    width: 16px;
    height: 16px;
    margin-top: -5px;
    border: none;
    outline: none;
    box-shadow: none;
    border-radius: 50%;
    background-color: var(--c-t0);
    cursor: pointer;
  }
}
.values {
  position: absolute;
  left: 0;
  right: 0;
  top: 20px;
  display: flex;
  justify-content: space-between;
  font-size: 12px;
  line-height: 16px;
  color: var(--c-t2);
}
</style>