<script setup lang="ts" generic="T extends SelectOption">
import { computed, onBeforeUnmount, onMounted, ref, type CSSProperties } from 'vue'
import { ChevronDownIcon } from '@lucide/vue'

export interface SelectOption {
  value: string
  name: string
  disabled?: boolean
}

const props = withDefaults(defineProps<{
  options: readonly T[]
  placeholder?: string
  /** Show the menu-footer slot. */
  footer?: boolean
}>(), {
  placeholder: 'Select',
  footer: true,
})

const model = defineModel<string>()
const open = ref(false)
const root = ref<HTMLElement>()
const trigger = ref<HTMLElement>()
const menu = ref<HTMLElement>()
const menuStyle = ref<CSSProperties>({})

const selected = computed(() =>
  props.options.find((option) => option.value === model.value)
)

const updatePosition = () => {
  const rect = trigger.value?.getBoundingClientRect()
  if (!rect) return

  const gap = 4
  const viewportPadding = 8
  const maxHeight = Math.max(180, Math.min(380, window.innerHeight - viewportPadding * 2))
  const estimatedHeight = Math.min(maxHeight, props.options.length * 36 + 12)
  const openUp = rect.bottom + estimatedHeight + gap > window.innerHeight - viewportPadding
    && rect.top > estimatedHeight + gap

  menuStyle.value = {
    left: `${Math.max(viewportPadding, Math.min(rect.left, window.innerWidth - rect.width - viewportPadding))}px`,
    width: `${rect.width}px`,
    maxHeight: `${maxHeight}px`,
    top: openUp ? 'auto' : `${rect.bottom + gap}px`,
    bottom: openUp ? `${window.innerHeight - rect.top + gap}px` : 'auto',
  }
}

const toggle = () => {
  if (!open.value) updatePosition()
  open.value = !open.value
}

const choose = (value: string) => {
  model.value = value
  open.value = false
}

const reposition = () => {
  if (open.value) updatePosition()
}

const handleDocumentClick = (event: MouseEvent) => {
  if (!open.value) return
  const target = event.target as Node | null
  if (target && (root.value?.contains(target) || menu.value?.contains(target))) return
  open.value = false
}

onMounted(() => {
  document.addEventListener('click', handleDocumentClick)
  window.addEventListener('resize', reposition)
  window.addEventListener('scroll', reposition, true)
})
onBeforeUnmount(() => {
  document.removeEventListener('click', handleDocumentClick)
  window.removeEventListener('resize', reposition)
  window.removeEventListener('scroll', reposition, true)
})
</script>

<template>
  <div ref="root" class="select-field">
    <button
      ref="trigger"
      type="button"
      class="trigger"
      :aria-expanded="open"
      @click="toggle">
      <span class="value">
        <slot name="selected" :option="selected">
          <span class="name">{{ selected?.name ?? placeholder }}</span>
        </slot>
      </span>
      <ChevronDownIcon class="chevron" :class="{ open }" :size="18"/>
    </button>

    <Teleport to="body">
      <Transition name="drop">
        <div
          v-if="open"
          ref="menu"
          class="menu"
          role="listbox"
          :style="menuStyle"
          @click.stop>
          <button
            v-for="option in options"
            :key="option.value"
            type="button"
            class="option"
            :class="{ selected: option.value === model }"
            :disabled="option.disabled"
            role="option"
            :aria-selected="option.value === model"
            @click="choose(option.value)">
            <slot name="option" :option="option">
              <span class="name">{{ option.name }}</span>
            </slot>
          </button>
          <div v-if="footer && $slots['menu-footer']" class="menu-footer">
            <slot name="menu-footer"/>
          </div>
        </div>
      </Transition>
    </Teleport>
  </div>
</template>

<style lang="scss" scoped>
.select-field {
  position: relative;
  width: 100%;
}
.trigger {
  width: 100%;
  min-height: 32px;
  padding: 4px 6px 4px 8px;
  display: flex;
  align-items: center;
  gap: 8px;
  border: none;
  border-radius: var(--border-r);
  background-color: var(--c-b0a);
  color: var(--c-t0);
  cursor: pointer;
  &:hover {
    background-color: var(--c-b4a);
  }
}
.value {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  text-align: left;
}
.name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.chevron {
  flex: none;
  color: var(--c-t2);
  transition: transform .15s;
  &.open {
    transform: rotate(180deg);
  }
}
.menu {
  position: fixed;
  z-index: 10000;
  overflow-y: auto;
  padding: 4px;
  border-radius: calc(var(--border-r) + 2px);
  background-color: var(--c-b2);
  color: var(--c-t0);
  box-shadow: 0 8px 24px #0008;
}
.option {
  width: 100%;
  min-height: 32px;
  padding: 4px 6px 4px 8px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  border: none;
  border-radius: var(--border-r);
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
  &:hover,
  &.selected {
    background-color: var(--c-b4a);
  }
  &:disabled {
    cursor: not-allowed;
    color: var(--c-t2a);
  }
}
.menu-footer {
  position: sticky;
  bottom: -4px;
  margin-top: 4px;
  padding: 6px 4px 4px;
  border-top: 1px solid var(--c-b4a);
  background-color: var(--c-b2);
}
.drop-enter-active,
.drop-leave-active {
  transition: opacity .12s, transform .12s;
  transform-origin: top;
}
.drop-enter-from,
.drop-leave-to {
  opacity: 0;
  transform: translateY(-4px);
}
</style>