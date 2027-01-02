<script setup lang="ts">
import { toRefs } from 'vue'
import type { SelectorOption } from '@/types'

// Component parameters
const props = withDefaults(defineProps<{
  name?: string
  options: Record<string, SelectorOption>
  disabled?: boolean
  squared?: boolean
  background?: boolean
  point?: string | null
}>(), {
  name: () => Math.random().toString(),
  disabled: false,
  squared: false,
  background: true,
  point: null,
})
// Component v-model
const value = defineModel<unknown>()

// Component parameters to variables
const { name, options, disabled, squared, background, point } = toRefs(props)

// Default setup
value.value ??= Object.keys(options.value)[0]
</script>

<template>
  <div class="selector">
    <template v-for="(option, index) in options" :key="index">
      <input type="radio"
        v-model="value"
        :name="name"
        :value="index"
        :id="name +'_'+ index"
        :disabled="disabled || option?.disabled"
      />
      <label class="btn"
        :for="name +'_'+ index"
        :title="option?.name"
        :class="{
          'btn--quad': squared,
          'point': index === point
        }"
        :style="{
          '--selectColor':   option?.color,
          '--selectColorFg': option?.color ? 'white' : null,
        } as any">
        <component :is="option?.icon"/>
        {{ squared ? null : option?.name }}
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
  background-color: v-bind('background ? "var(--c-b0a)" : "transparent"');
  padding: 6px;
  display: flex;
  flex-wrap: wrap;
  gap: v-bind('squared ? "0" : "6px"');
  border-radius: calc(var(--border-r) + 6px);
  --selectColor: var(--c-t0);
  --selectColorFg: var(--c-b0);
  input[type="radio"] {
    display: none;
    & + label {
      min-height: 24px;
      min-width: unset;
      height: v-bind('squared ? "30px" : "none"');
      width:  v-bind('squared ? "30px" : "none"');
      flex: 1;
      &.point {
        color: var(--selectColor);
      }
    }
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
}
</style>
