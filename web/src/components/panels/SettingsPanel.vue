<script setup lang="ts">
import { storeToRefs } from 'pinia'
import { useSettingsStore } from '@/stores'
import SelectorRadios2 from '../ui/SelectorRadios2.vue'
import {
  FoldHorizontalIcon, LayoutDashboardIcon, LayoutGridIcon, ScanIcon, GapHorizontalIcon, SquareRoundCornerIcon,
  UnfoldHorizontalIcon, RulerIcon, SunMoonIcon, SpotlightIcon, ImageIcon, SquareDimensionsIcon, FolderIcon,
  EyeIcon, MonitorIcon, AppWindowIcon, RulerDimensionLineIcon, EyeClosedIcon, SunIcon, MoonIcon, RefreshCwIcon,
} from '@lucide/vue'
import { CircleDoubleIcon, LayoutBarsIcon, LayoutGridAspectIcon } from '@/components/icons'
import { h } from 'vue'

// Store with customization settings
const settings = useSettingsStore()
const {
  size, isStrictSize, lines, gap, extGap, radius, orientation,
  theme, ambient, zen, wallLayout, albumsLayout, lineWidth, openPreviewTo,
} = storeToRefs(settings)
</script>

<template>
  <div class="outer">
    <h4>Customization</h4>

    <!-- Theme selection -->
    <div class="label-group">
      <div class="label">
        <SunMoonIcon :size="16"/>
        <label>Theme</label>
      </div>
    </div>
    <SelectorRadios2 name="theme" v-model.number="theme" :options="[
      { name: 'Auto',  value: 'auto',  icon: RefreshCwIcon },
      { name: 'Light', value: 'light', icon: SunIcon },
      { name: 'Dark',  value: 'dark',  icon: MoonIcon },
    ]"
    />

    <!-- Image highlight (on hover) -->
    <div class="label-group">
      <div class="label">
        <SpotlightIcon :size="16"/>
        <label>Ambient</label>
      </div>
      <label class="switch"><input type="checkbox" v-model.number="ambient"/><div/></label>
    </div>

    <!-- Hide elements, focus on media -->
    <div class="label-group">
      <div class="label">
        <CircleDoubleIcon :size="16"/>
        <label>Zen mode</label>
      </div>
      <label class="switch"><input type="checkbox" v-model.number="zen"/><div/></label>
    </div>

    <!-- Choose card size -->
    <div class="label-group">
      <div class="label">
        <RulerIcon :size="16"/>
        <label>{{ orientation === 'w' ?
          'Width' :
          (orientation === 'h' ?
            'Height' :
            'Size') }}
        </label>
      </div>
      <input type="number" min="144" max="1080" v-model.number="size" class="text-box small" step="2" :disabled="!!lines"/>
    </div>
    <input type="range" step="2" min="144" max="1080" v-model.number="size" :disabled="!!lines"/>

    <!-- Choose gap size -->
    <div class="label-group">
      <div class="label">
        <GapHorizontalIcon :size="16"/>
        <label>Gap</label>
      </div>
      <input type="number" min="0" max="32" v-model.number="gap" class="text-box small"/>
    </div>
    <input type="range" min="0" max="32" v-model.number="gap"/>

    <!-- Toggle gaps at window edges -->
    <div class="label-group">
      <div class="label">
        <ScanIcon :size="16"/>
        <label>External gap</label>
      </div>
      <label class="switch"><input type="checkbox" v-model.number="extGap"/><div/></label>
    </div>

    <!-- Choose corner radius -->
    <div class="label-group">
      <div class="label">
        <SquareRoundCornerIcon :size="16"/>
        <label>Radius</label>
      </div>
      <input type="number" min="0" max="32" v-model.number="radius" class="text-box small"/>
    </div>
    <input type="range" min="0" max="32" v-model.number="radius"/>

    <!-- Choose media card layout -->
    <div class="label-group">
      <div class="label">
        <ImageIcon :size="16"/>
        <label>Media layout</label>
      </div>
    </div>
    <SelectorRadios2 name="layout"  v-model="wallLayout" grid no-center :options="[
      { name: 'Justified', value: 'justified', icon: (props) => h(LayoutDashboardIcon, {...props, style:{transform:'rotate(90deg)'}}) },
      { name: 'Masonry',   value: 'masonry',   icon: LayoutDashboardIcon },
      { name: 'Grid',      value: 'grid',      icon: LayoutGridAspectIcon },
      { name: 'Squares',   value: 'squares',   icon: LayoutGridIcon },
    ]"
    />

    <template v-if="wallLayout !== 'justified'">
      <div class="label-group">
        <div class="label">
          <SquareDimensionsIcon :size="16"/>
          <label>Coverage</label>
        </div>
      </div>
      <SelectorRadios2 name="covarage" v-model.number="isStrictSize" :options="[
        { name: 'Fill',   value: false, icon: UnfoldHorizontalIcon },
        { name: 'Strict', value: true,  icon:   FoldHorizontalIcon },
      ]"
      />
    </template>

    <!-- Choose sub-album layout -->
    <div class="label-group">
      <div class="label">
        <FolderIcon :size="16"/>
        <label>Albums layout</label>
      </div>
    </div>
    <SelectorRadios2 name="albumsLayout" v-model.number="albumsLayout" :options="[
      { name: 'Hide',  value: 'hide',  icon: EyeClosedIcon },
      { name: 'Grid',  value: 'grid',  icon: LayoutGridIcon },
      { name: 'Lines', value: 'lines', icon: LayoutBarsIcon },
    ]"
    />

    <!-- Choose line column width -->
    <template v-if="albumsLayout === 'lines'">
      <div class="label-group">
        <div class="label">
          <RulerDimensionLineIcon :size="16"/>
          <label>Line width</label>
        </div>
        <input type="number" min="0" max="3840" v-model.number="lineWidth" class="text-box small"/>
      </div>
      <input type="range" min="0" max="3840" v-model.number="lineWidth"/>
    </template>

    <!-- Open fullscreen directly from preview -->
    <div class="label-group">
      <div class="label">
        <EyeIcon :size="16"/>
        <label>Open media</label>
      </div>
    </div>
    <SelectorRadios2 name="openPreviewTo" v-model.number="openPreviewTo" :options="[
      { name: 'Fit',    value: 'fit',    icon: SquareDimensionsIcon },
      { name: 'Screen', value: 'screen', icon: MonitorIcon },
      { name: 'Window', value: 'window', icon: AppWindowIcon },
    ]"
    />

    <button class="btn" @click="settings.reset">Reset</button>
  </div>
</template>

<style lang="scss" scoped>
.outer {
  min-width: 0;
  width: 250px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
button {
  margin-top: 12px;
  background-color: var(--c-b0a);
}
h4 {
  text-align: center;
}
</style>
