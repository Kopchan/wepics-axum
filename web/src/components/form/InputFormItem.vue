<script setup lang="ts">
/** Form item: Input field */

import type { Component } from 'vue'
import FormItemWrap from './FormItemWrap.vue'
import type { FetchErrorPayload } from '@/helpers'

defineProps<{
  name: string
  label?: string
  error?: FetchErrorPayload | null
  icon?: Component
  required?: boolean
  type?: string
  step?: number
  min?: number
  max?: number
  placeholder?: string
}>()

const form = defineModel<Record<string, unknown>>({ required: true })
</script>

<template>
  <FormItemWrap
    :name="name"
    :label="label"
    :icon="icon"
    :error="error">
    <template #label-extra>
      <slot name="label-extra"/>
    </template>
    <input
      class="text-box"
      v-model="form[name]"
      :type="type"
      :placeholder="placeholder"
      :required="required"
      :step="step"
      :min="min"
      :max="max"
    />
  </FormItemWrap>
</template>
