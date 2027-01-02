<script setup lang="ts">
import { toRefs } from 'vue'
import type { SelectorOption } from '@/types'

// Component parameters
const props = withDefaults(defineProps<{
  name?: string
  options: readonly SelectorOption[]
  disabled?: boolean
  squared?: boolean
  background?: boolean
  point?: string | number | null
  noCenter?: boolean
  grid?: boolean
  columnWidth?: number
  /** Turn the radio group into a multi-select checkbox group. */
  multiple?: boolean
}>(), {
  name: () => Math.random().toString(),
  disabled: false,
  squared: false,
  background: true,
  point: null,
  noCenter: false,
  grid: false,
  columnWidth: 100,
  multiple: false,
})
// Component v-model
const value = defineModel<unknown>()

// Whether the option is selected in multi-select
const isSelected = (optionValue: unknown) =>
  Array.isArray(value.value) && value.value.includes(optionValue)

// Toggle option in multi-select
const toggleOption = (optionValue: unknown) => {
  const current = Array.isArray(value.value) ? value.value : []
  value.value = current.includes(optionValue)
    ? current.filter((item) => item !== optionValue)
    : [...current, optionValue]
}

// Component parameters to variables
const { name: selectorName, options, disabled, squared, background, point } = toRefs(props)

</script>

<template>
  <div class="selector"
    :style="`--column-width: ${columnWidth}px`"
    :class="{
      'no-center': noCenter,
      'grid': grid,
      'squared': squared,
      'background': background
    }">
    <template v-for="(option, index) in options" :key="index">
      <input
        v-if="!multiple"
        type="radio"
        v-model="value"
        :name="selectorName"
        :value="option.value"
        :id="selectorName +'_'+ index"
        :disabled="disabled || option?.disabled"
      />
      <input
        v-else
        type="checkbox"
        :checked="isSelected(option.value)"
        :id="selectorName +'_'+ index"
        :disabled="disabled || option?.disabled"
        @change="toggleOption(option.value)"
      />
      <label class="btn"
        :for="selectorName +'_'+ index"
        :title="option?.name"
        :class="{
          'btn--quad': squared,
          'point': index === point,
        }"
        :style="{
          '--selectColor':   option?.color,
          '--selectColorFg': option?.color ? 'white' : null,
        } as any">
        <component :is="option?.icon" :size="20"/>
        {{ squared ? null : option.name ?? option.value }}
      </label>
    </template>
  </div>
</template>

<style lang="scss" scoped>
.btn {
  height: unset;
  white-space: pre-line;
}
.selector {
  padding: 6px;
  display: flex;
  grid-template-columns: repeat(auto-fill, minmax(var(--column-width), 1fr));
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
  border-radius: calc(var(--border-r) + 6px);
  --selectColor: var(--c-t0);
  --selectColorFg: var(--c-b0);
  &.grid {
    display: grid
  }
  label {
    display: flex;
    justify-content: center;
    gap: 6px;
    padding: 0 4px;
    min-height: 24px;
    min-width: unset;
    height: none;
    width:  none;
    flex: 1;
    &.point {
      color: var(--selectColor);
    }
  }
  input[type="radio"],
  input[type="checkbox"] {
    display: none;
    &:checked + label {
      background-color: var(--selectColor);
      color: var(--selectColorFg);
    }
    &:disabled + label {
      background-color: transparent;
      cursor: not-allowed;
      color: var(--c-t2a);
    }
    &:disabled:checked + label {
      background-color: var(--c-t2a);
      cursor: not-allowed;
      color: var(--c-b2);
    }
  }
  &.no-center label {
    justify-content: flex-start !important;
  }
  &.background {
    background-color: var(--c-b0a);
  }
  &.squared {
    gap: 0;
    label {
      height: 30px;
      width:  30px;
    }
  }
}
</style>
