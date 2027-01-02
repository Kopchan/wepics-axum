<script setup lang="ts">
import { useServerSetupsStore } from '@/stores'
import type { Rating } from '@/types'
import { storeToRefs } from 'pinia'
import { computed } from 'vue'

const props = defineProps<{
  level?: string | number
  rating?: Rating
}>()

//const emit = defineEmits(['blur-change'])

const { ageRatings } = storeToRefs(useServerSetupsStore())

const rating = props.rating ?? computed(() => ageRatings.value?.find(r => r.level === props.level))

// Expose blur state to the parent

//watch(rating, (newVal) => {
//  emit('blur-change', newVal?.preset === 'blur')
//})
</script>

<template>
  <p
    class="rating"
    :style="{ color: rating?.color }"
    :title="rating?.description">
    {{ rating?.code }}
  </p>
</template>

<style lang="scss" scoped>
.rating {
  text-shadow: 1px 1px 0px black;
  font-weight: 600;
  font-size: 18px;
}
</style>
