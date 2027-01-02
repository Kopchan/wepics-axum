<script setup lang="ts">
import { TheHeader, SideBar, MediaViewer } from '@/components'
import { useRouterHandlerStore, useServerSetupsStore, useSettingsStore, useIndexerStore } from '@/stores'
import { storeToRefs } from 'pinia'
import { computed, onMounted, watch, watchEffect } from 'vue'
import { useWindowScroll } from '@vueuse/core'
import { useRoute } from 'vue-router'
import { setupTheme } from './helpers'
import SvgFilters from './components/SvgFilters.vue'
import '@fontsource-variable/roboto-flex'

// Theme set by the user and other settings
const { theme, scroll } = storeToRefs(useSettingsStore())
// Viewer open status
const  { viewerOpened } = storeToRefs(useRouterHandlerStore())
// Preload server setups
useServerSetupsStore().preLoad()

onMounted(() => {
  // Remove auto theme if user set a specific one
  if (theme.value === 'light' ||
      theme.value === 'dark')
    setupTheme(theme.value)

  // Single subscription to indexing progress for the whole client
  useIndexerStore().connect()
})

// Find out if the page is scrolled
const { y: yScroll } = useWindowScroll()
const isScrolledDown = computed(() => yScroll.value > 0)

// Set new theme if user changed it
watch(theme, () => setupTheme(theme.value))

// Current route
const route = useRoute()

// If the route name ends with Image, change scroll and viewer status
watch(
  () => route?.name,
  () => {
    viewerOpened.value = typeof route.name === 'string' && route.name.endsWith("Media")
    scroll.value = !viewerOpened.value
  },
  { immediate: true },
)

// Toggle classes based on watched settings from initialization
watchEffect(() => document.body.classList.toggle('no-scroll', !scroll.value))
watchEffect(() => document.body.classList.toggle('scrolled', isScrolledDown.value))
watchEffect(() => document.body.classList.toggle('viewer', viewerOpened.value))

</script>

<template>
  <TheHeader/>
  <SideBar/>
  <RouterView/>
  <MediaViewer v-if="viewerOpened"/>
  <SvgFilters/>
</template>

<style lang="scss">
body.no-scroll {
  overflow: hidden;
}
body.zen.viewer {
  .page, .sidebar, header {
    opacity: 0;
    transition: 0.1s, opacity 1s;
  }
}
</style>
