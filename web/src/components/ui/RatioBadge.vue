<script setup lang="ts">
withDefaults(defineProps<{
  prefix?: string
  numerator: string
  denominator: string
  suffix?: string
}>(), {
  prefix: '',
  suffix: '',
})
</script>

<template>
  <span class="ratio-mark">
    <span class="marker left">{{ prefix }}</span>
    <span class="ratio-box">
      <span class="slot numerator">{{ numerator }}</span>
      <span class="slot colon">:</span>
      <span class="slot denominator">{{ denominator }}</span>
    </span>
    <span class="marker right">{{ suffix }}</span>
  </span>
</template>

<style lang="scss" scoped>
.ratio-mark {
  display: inline-grid;
  grid-template-columns: 1ch auto 1ch;
  align-items: center;
  justify-items: center;
  color: var(--c-t2);
  font-size: 12px;
  line-height: 16px;
  font-variant-numeric: tabular-nums;
}
.marker {
  display: block;
  width: 1ch;
  text-align: center;
}
.ratio-box {
  display: inline-grid;
  grid-template-columns: 4ch 1ch 3ch;
  align-items: center;
  justify-items: center;
  min-width: 72px;
  padding: 2px 4px;
  border-radius: 7px;
  border: 1px solid var(--c-b4a);
  background-color: var(--c-b0a);
}
.slot {
  display: block;
  overflow: hidden;
  white-space: nowrap;
}
.numerator {
  text-align: right;
}
.denominator {
  text-align: left;
}
</style>