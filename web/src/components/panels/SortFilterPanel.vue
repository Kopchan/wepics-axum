<script setup lang="ts">
import { computed, watch } from 'vue'
import { storeToRefs } from 'pinia'
import { useRouterHandlerStore } from '@/stores'
import { mediaSortTypes, albumSortTypes, type MediaTypeShort } from '@/api'
import { FILTER_LIMITS, RATIO_PRESETS, RESOLUTION_PRESETS } from '@/helpers'
import { RangeSlider, SelectorRadios2, SelectField, RatioBadge } from '@/components/ui'
import {
  ArrowDown10Icon, ArrowDownAZIcon, ArrowUp10Icon, ArrowUpAZIcon, CircleXIcon,
  ClapperboardIcon, FoldersIcon, ImageIcon, ImagesIcon, ListTreeIcon, Music2Icon,
  ProportionsIcon, RulerDimensionLineIcon, SaveIcon, ShapesIcon, SproutIcon, VideoIcon,
} from '@lucide/vue'

// Parameters in query
const {
  sort,
  sortAlbums,
  isReverse,
  isReverseAlbums,
  nested,
  disrespect,
  randomSeed,
  types,

  sizeMin,
  sizeMax,
  megapixelsMin,
  megapixelsMax,
  resolutionMin,
  resolutionMax,
  shortSideMin,
  shortSideMax,
  widthMin,
  widthMax,
  heightMin,
  heightMax,
  resolutionPreset,
  resolutionStrict,
  resolutionOrientation,
  ratioPreset,
  ratioMin,
  ratioMax,
  proportionWidth,
  proportionHeight,
} = storeToRefs(useRouterHandlerStore())

const typeOptions: { value: MediaTypeShort; name: string; icon: typeof ImageIcon }[] = [
  { value: 'img', name: 'Images',   icon: ImageIcon },
  { value: 'vid', name: 'Videos',   icon: VideoIcon },
  { value: 'ani', name: 'Animated', icon: ClapperboardIcon },
  { value: 'aud', name: 'Audio',    icon: Music2Icon },
  { value: 'vec', name: 'Vector',   icon: ShapesIcon },
]

const formatSize = (value: number) =>
  value >= 1024
    ? `${Number((value / 1024).toFixed(2))} GB`
    : `${Number(value.toFixed(2))} MB`
const formatMegapixels = (value: number) => `${Number(value.toFixed(1))} MP`
const formatPixels = (value: number) => `${Math.round(value)} px`
const formatRatio = (value: number) => value.toFixed(2)
const formatProportion = (value: number) => `${Number(value.toFixed(1))}`

const strictResolution = computed({
  get: () => resolutionStrict.value,
  set: (value: boolean) => { resolutionStrict.value = value },
})
const isFixedResolution = computed(() => {
  const preset = RESOLUTION_PRESETS.find((item) => item.value === resolutionPreset.value)
  return !!(preset?.width && preset.height)
})

watch(strictResolution, (strict) => {
  if (strict) ratioPreset.value = 'any'
}, { immediate: true })
</script>

<template>
  <div class="outer">
    <h4>Sort & Filter</h4>

    <!-- Types -->
    <div class="label-group">
      <div class="label">
        <ImagesIcon :size="16"/>
        <label>Type</label>
      </div>
    </div>
    <SelectorRadios2
      :options="typeOptions"
      v-model="types"
      name="mediaTypes"
      multiple
      no-center
      grid
      :column-width="90"
    />

    <!-- Sorting -->
    <div class="label-group">
      <div class="label">
        <ImagesIcon :size="16"/>
        <label>Media sort</label>
      </div>
      <button
        @click="isReverse = !isReverse"
        :disabled="sort === 'random'"
        :class="{
          'btn': true,
          'reverse': true,
          'btn--inverse': isReverse,
        }">
        Reverse
        <template v-if="sort == 'name'">
          <ArrowUpAZIcon :size="20" v-if="isReverse"/>
          <ArrowDownAZIcon :size="20" v-else/>
        </template>
        <template v-else>
          <ArrowUp10Icon :size="20" v-if="isReverse"/>
          <ArrowDown10Icon :size="20" v-else/>
        </template>
      </button>
    </div>

    <SelectorRadios2
      :options="mediaSortTypes"
      v-model="sort"
      name="mediasSort"
      no-center
      grid
    />

    <div class="label-group">
      <div class="label">
        <ListTreeIcon :size="16"/>
        <label>Show nested media</label>
      </div>
      <label class="switch"><input type="checkbox" v-model.number="nested"/><div/></label>
    </div>

    <!-- Albums -->
    <div class="label-group">
      <div class="label">
        <FoldersIcon :size="16"/>
        <label>Albums sort</label>
      </div>
      <button
        @click="isReverseAlbums = !isReverseAlbums"
        :disabled="sortAlbums === 'random'"
        :class="{
          'btn': true,
          'reverse': true,
          'btn--inverse': isReverseAlbums,
        }">
        Reverse
        <template v-if="sortAlbums == 'name'">
          <ArrowUpAZIcon :size="20" v-if="isReverseAlbums"/>
          <ArrowDownAZIcon :size="20" v-else/>
        </template>
        <template v-else>
          <ArrowUp10Icon :size="20" v-if="isReverseAlbums"/>
          <ArrowDown10Icon :size="20" v-else/>
        </template>
      </button>
    </div>

    <SelectorRadios2
      :options="albumSortTypes"
      v-model="sortAlbums"
      name="albumSort"
      no-center
      grid
    />

    <div class="label-group">
      <div class="label">
        <CircleXIcon :size="16"/>
        <label>Ignore custom order</label>
      </div>
      <label class="switch"><input type="checkbox" v-model.number="disrespect"/><div/></label>
    </div>

    <div class="label-group" v-if="sortAlbums === 'random' || sort === 'random'">
      <div class="label">
        <SproutIcon :size="16"/>
        <label>Random seed</label>
      </div>
      <input class="text-box small" type="number" v-model="randomSeed" maxlength="10" placeholder="null"/>
    </div>

    <!-- File size -->
    <div class="label-group">
      <div class="label">
        <SaveIcon :size="16"/>
        <label>File size</label>
      </div>
    </div>
    <RangeSlider
      v-model:low="sizeMin"
      v-model:high="sizeMax"
      :max="FILTER_LIMITS.sizeMb"
      :step="1"
      :format="formatSize"
      log
    />

    <!-- Megapixels -->
    <div class="label-group">
      <div class="label">
        <ImagesIcon :size="16"/>
        <label>Megapixels</label>
      </div>
    </div>
    <RangeSlider
      v-model:low="megapixelsMin"
      v-model:high="megapixelsMax"
      :max="FILTER_LIMITS.megapixels"
      :step="0.1"
      :format="formatMegapixels"
      log
      :log-min="0.01"
      :log-curve="1.2"
    />

    <!-- Resolution -->
    <div class="label-group">
      <div class="label">
        <RulerDimensionLineIcon :size="16"/>
        <label>Resolution</label>
      </div>
    </div>
    <SelectField v-model="resolutionPreset" :options="RESOLUTION_PRESETS" :footer="isFixedResolution">
      <template #selected="{ option }">
        <span class="resolution-option">
          <span class="resolution-main">
            <span class="resolution-name">{{ option?.name ?? 'Any' }}</span>
            <span v-if="option?.badge" class="resolution-badge">{{ option.badge }}</span>
          </span>
          <span v-if="option?.width" class="resolution-size">
            <span>{{ option.width }}</span>
            <span class="resolution-times">×</span>
            <span>{{ option.height }}</span>
          </span>
        </span>
      </template>
      <template #option="{ option }">
        <span class="resolution-option">
          <span class="resolution-main">
            <span class="resolution-name">{{ option.name }}</span>
            <span v-if="option.badge" class="resolution-badge">{{ option.badge }}</span>
          </span>
          <span v-if="option.width" class="resolution-size">
            <span>{{ option.width }}</span>
            <span class="resolution-times">×</span>
            <span>{{ option.height }}</span>
          </span>
        </span>
      </template>
      <template #menu-footer>
        <label class="resolution-strict">
          <span>Strict match</span>
          <span class="switch"><input type="checkbox" v-model="strictResolution"/><div/></span>
        </label>
      </template>
    </SelectField>

    <div v-if="isFixedResolution" class="orientation-toggle">
      <button
        class="btn"
        :class="{ 'btn--inverse': resolutionOrientation === 'sides' }"
        title="Use the entered sides as-is"
        @click="resolutionOrientation = 'sides'">
        Any
      </button>
      <button
        class="btn"
        :class="{ 'btn--inverse': resolutionOrientation === 'wide' }"
        title="Width is the larger side"
        @click="resolutionOrientation = 'wide'">
        Wide
      </button>
      <button
        class="btn"
        :class="{ 'btn--inverse': resolutionOrientation === 'tall' }"
        title="Height is the larger side"
        @click="resolutionOrientation = 'tall'">
        Tall
      </button>
    </div>

    <template v-if="resolutionPreset === 'custom-axes'">
      <div class="sub-label">
        Long side
      </div>
      <RangeSlider
        v-model:low="resolutionMin"
        v-model:high="resolutionMax"
        :max="FILTER_LIMITS.pixels"
        :step="10"
        :format="formatPixels"
        log
      />
      <div class="sub-label">
        Short side
      </div>
      <RangeSlider
        v-model:low="shortSideMin"
        v-model:high="shortSideMax"
        :max="FILTER_LIMITS.pixels"
        :step="10"
        :format="formatPixels"
        log
      />
    </template>
    <template v-else-if="resolutionPreset === 'custom-sides'">
      <div class="sub-label">
        Width
      </div>
      <RangeSlider
        v-model:low="widthMin"
        v-model:high="widthMax"
        :max="FILTER_LIMITS.pixels"
        :step="10"
        :format="formatPixels"
        log
      />
      <div class="sub-label">
        Height
      </div>
      <RangeSlider
        v-model:low="heightMin"
        v-model:high="heightMax"
        :max="FILTER_LIMITS.pixels"
        :step="10"
        :format="formatPixels"
        log
      />
    </template>

    <!-- Ratio -->
    <div class="label-group">
      <div class="label">
        <ProportionsIcon :size="16"/>
        <label>Ratio</label>
      </div>
    </div>
    <SelectField v-model="ratioPreset" :options="RATIO_PRESETS">
      <template #selected="{ option }">
        <span class="ratio-option">
          <span>{{ option?.name ?? 'Any ratio' }}</span>
          <RatioBadge v-if="option?.badge" v-bind="option.badge"/>
        </span>
      </template>
      <template #option="{ option }">
        <span class="ratio-option">
          <span>{{ option.name }}</span>
          <RatioBadge v-if="option.badge" v-bind="option.badge"/>
        </span>
      </template>
    </SelectField>
    <RangeSlider
      v-if="ratioPreset === 'custom'"
      v-model:low="ratioMin"
      v-model:high="ratioMax"
      :max="FILTER_LIMITS.ratio"
      :step="0.01"
      :format="formatRatio"
      log
      :log-min="0.01"
    />
    <template v-else-if="ratioPreset === 'proportions'">
      <div class="proportion-head">
        <span>Numerator</span>
        <span>{{ formatProportion(proportionWidth) }}</span>
      </div>
      <input
        type="range"
        min="1"
        max="64"
        step="0.5"
        v-model.number="proportionWidth"
      />
      <div class="proportion-head">
        <span>Denominator</span>
        <span>{{ formatProportion(proportionHeight) }}</span>
      </div>
      <input
        type="range"
        min="1"
        max="64"
        step="0.5"
        v-model.number="proportionHeight"
      />
    </template>
  </div>
</template>

<style lang="scss" scoped>
.outer {
  width: 250px;
  display: flex;
  flex-direction: column;
  gap: 8px
}
h4 {
  text-align: center;
}
.reverse {
  gap: 6px
}
.small {
  width: 75px;
}
.filter-separator {
  height: 1px;
  background-color: var(--c-b0a);
  margin: 4px 0;
}
.sub-label {
  font-size: 12px;
  color: var(--c-t2);
  margin-top: 2px;
}
.mode-toggle {
  display: flex;
  gap: 4px;
  .btn {
    height: 24px;
    font-size: 11px;
    padding: 0 6px;
  }
}
.resolution-option {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}
.resolution-main {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 5px;
}
.resolution-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.resolution-badge {
  flex: none;
  padding: 1px 5px;
  border-radius: 6px;
  background-color: var(--c-b4a);
  color: var(--c-t2);
  font-size: 10px;
  line-height: 14px;
}
.resolution-size {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  color: var(--c-t2);
  font-size: 10px;
  white-space: nowrap;
}
.resolution-times {
  color: var(--c-t4);
}
.resolution-strict {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 13px;
}
.orientation-toggle {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 4px;
  .btn {
    height: 24px;
    font-size: 11px;
    padding: 0 4px;
  }
}
.proportion-head {
  display: flex;
  justify-content: space-between;
  font-size: 12px;
  color: var(--c-t2);
}
.ratio-option {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
select {
  width: 100%;
}
</style>
