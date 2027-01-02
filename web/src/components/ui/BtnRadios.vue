<script setup lang="ts">
import { toRefs } from 'vue'

// Component parameters
const props = defineProps<{
  name?: string
  options: Record<string, string>
  disabled?: boolean
}>()
// Component v-model
const value = defineModel<string>()

// Component parameters to variables
const { name, options, disabled } = toRefs(props)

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
        :disabled="disabled"
      />
      <label :for="name +'_'+ index" class="btn">{{ option }}</label>
    </template>
  </div>
</template>

<style lang="scss" scoped>
.btn {
  height: unset;
  white-space: pre-line;
}
.selector {
  background-color: var(--c-b0a);
  padding: 6px;
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  border-radius: calc(var(--border-r) + 6px);
  input[type="radio"] {
    display: none;
    & + label {
      min-height: 24px;
      flex: 1;
    }
    &:checked + label {
      background-color: var(--c-t0);
      color: var(--c-b0);
      &:hover {
        background-color: var(--c-t2);
      }
      &:active {
        background-color: var(--c-t2a);
      }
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
