<script setup lang="ts">
/** Wrapper for any form item */

import type { FetchErrorPayload } from '@/helpers'
import type { Component } from 'vue'

defineProps<{
  label?: string
  name: string
  icon?: Component
  error?: FetchErrorPayload | null
}>()
</script>

<template>
  <div class="form-item-wrap">
    <div class="label-group" v-if="label">
      <div class="label">
        <component :is="icon" :size="16" v-if="icon"/>
        <label>{{ label }}</label>
      </div>
      <slot name="label-extra"/>
    </div>

    <div class="slot">
      <slot/>
    </div>

    <div class="errors">
      <p v-for="(err, index) in (error?.errors as Record<string, string[]> | undefined)?.[name]" :key="index">
        {{ err }}
      </p>
    </div>
  </div>
</template>

<style lang="scss" scoped>
.label {
  display: flex;
  justify-content: space-between;
  align-items: center;
}
.slot {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-top: 8px;
  margin-bottom: 4px;
  ::v-deep(> *) {
    flex: 1;
  }
}
.errors {
  min-height: 14px;
  font-size: 12px;
  color: var(--red);
}
</style>
