<script setup lang="ts">
import { PinIcon, PinOffIcon } from '@lucide/vue'
import { storeToRefs } from 'pinia'
import { useAuthStore, useRouterHandlerStore, useSidebarStore } from '@/stores'
import { SITE_NAME } from '@/config'
import { humanFileSize } from '@/helpers'

const { isOpened, isPinned, serverSpace } = storeToRefs(useSidebarStore())
const { albumData, targetAlbum } = storeToRefs(useRouterHandlerStore())
const { user } = storeToRefs(useAuthStore())

const buildType = __BUILD_TYPE__
const commitHash = __COMMIT_HASH__
//const commitDateISO = new Date(__COMMIT_DATE__).toLocaleString('sv-SE')
//const commitDate = commitDateISO.slice(2, 16)
const buildTime = new Date(__BUILD_TIME__).toLocaleString('sv-SE')
const appLinkBase = 'https://github.com/kopchan/wepics-vue'


</script>

<template>
  <aside
    class="sidebar"
    :class="{opened: isOpened, pinned: isPinned}">
    <div class="under-header">
      <h2 class="album-name">
        {{ (targetAlbum === 'root') ? 'Home' : albumData?.name }}
      </h2>
    </div>
    <div class="sidebar-content">
      <div class="btns-place">
        <button
          class="btn pin-sidebar-btn"
          title="Pin/Unpin sidebar"
          @click="isPinned = !isPinned">
          <PinIcon v-if="!isPinned" :size="20"/>
          <PinOffIcon v-else :size="20"/>
        </button>
      </div>

      <div class="item tree stretch">
        <p class="title">Album tree</p>
        <p>TODO</p>
      </div>

      <div class="card space bottom" v-if="user?.isAdmin">
        <p class="title">Space on server</p>
        <div class="storage-container">
          <div class="storage-bar">
            <div class="segment system"
              :style="{ width: ((serverSpace?.systemUsed ?? 0) / (serverSpace?.total ?? 1) * 100) + '%' }">
              <span class="tooltip" v-if="serverSpace?.systemUsed">sys {{ humanFileSize(serverSpace?.systemUsed ?? 0) }}</span>
              <span class="inside">{{ Math.round((serverSpace?.systemUsed ?? 0) / (serverSpace?.total ?? 1) * 100) }}%</span>
            </div>
            <div class="segment app"
              :style="{ width: ((serverSpace?.appUsed ?? 0) / (serverSpace?.total ?? 1) * 100) + '%' }">
              <span class="tooltip" v-if="serverSpace?.appUsed">app {{ humanFileSize(serverSpace?.appUsed ?? 0) }}</span>
              <span class="inside">{{ Math.round((serverSpace?.appUsed ?? 0) / (serverSpace?.total ?? 1) * 100) }}%</span>
            </div>
            <div class="segment free">
              <span class="inside">{{ Math.round((serverSpace?.free ?? 0) / (serverSpace?.total ?? 1) * 100) }}%</span>
            </div>
          </div>
        </div>
        <div class="labels">
          <span class="total">{{     humanFileSize(serverSpace?.total ?? 0) }} total</span>
          <span class="free">free {{ humanFileSize(serverSpace?.free  ?? 0) }}</span>
        </div>
      </div>

      <footer class="item bottom">
        <div class="sitename">
          <span class="icon-bg"/>
          <h1>{{ SITE_NAME }}</h1>
        </div>
        <div class="buildinfo">
          <template v-if="buildType === 'dev'">
            <span class="mode">DEV mode</span>
            <span class="dot">•</span>
          </template>
          <a class="source commit" v-if="commitHash" :href="`${appLinkBase}/tree/${commitHash}`">{{ commitHash }}</a>
          <a class="source" v-else :href="appLinkBase">Github</a>
          <template v-if="buildTime">
            <span class="dot">•</span>
            <span class="tbuild">{{ buildType === 'dev'
              ? buildTime.slice(2, 16)
              : buildTime.slice(0, 10)
            }}</span>
          </template>
        </div>
      </footer>
    </div>
    <div class="resizer">
      <div class="bar"/>
    </div>
  </aside>
</template>

<style lang="scss" scoped>
.sidebar {
  z-index: 50;
  position: fixed;
  top: 0;
  left: calc(var(--sidebar-width) * -1);
  width: var(--sidebar-width);
  padding-top: var(--header-height);
  min-width: 250px;
  max-width: 80%;
  height: 100%;
  background: linear-gradient(90deg, var(--c-b0), var(--c-b0a));
  backdrop-filter: blur(var(--div-blur));
  overflow-x: hidden;
  box-sizing: border-box;
  opacity: 0;
  transition: left 0.1s, opacity 0.1s;
  display: grid;
  grid-template-columns: 1fr 0; //16px;
  @media (max-width: 450px) {
    left: -100%;
    width: 100vw;
    background: var(--c-b0a);
  }
}
.under-header {
  position: absolute;
  height: var(--header-height);
  display: flex;
  justify-content: center;
  align-items: center;
  width: 100%;
  opacity: 0;
  transition: opacity .2s;
  .album-name {
    font-weight: 300;
  }
}

:global(body.zen.scrolled .under-header) {
  opacity: 1;
}
:global(body:has(header:hover) .under-header) {
  opacity: 0 !important;
}

.sidebar-content {
  box-sizing: border-box;
  //padding: 8px 0 8px 8px;
  padding: 0 max(2px, var(--gap));
  padding-bottom: 8px;
  display: flex;
  flex-direction: column;
  overflow: auto;
  gap: max(6px, var(--gap));
  width: 100%;
  height: 100%;
  // Quick buttons
  .btns-place {
    display: grid;
    grid-template-columns: 1fr 1fr 1fr;
    gap: 8px;
    @media (max-width: 716px) {
      .pin-sidebar-btn {
        display: none;
      }
    }
  }
  .card {
    background: var(--c-b2a);
    padding: 12px;
    border-radius: var(--border-r);
  }
  .title {
    text-align: center;
    margin-bottom: 12px;
  }
  .stretch {
    flex-grow: 1;
  }
  .item + .bottom {
    margin-top: auto;
  }
}

// Info card about server storage
.space {
  .storage-container {
    position: relative;
    margin-top: 28px;
    margin-bottom: 8px;
  }
  .storage-bar {
    display: flex;
    height: 24px;
    width: 100%;
    background-color: #e0e0e0;
    border-radius: 6px;
  }
  .segment {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    height: 100%;
    transition: width 0.3s ease;
    --accent: transparent;
    background-color: var(--accent);
    &:first-child {
      border-radius: 6px 0 0 6px ;
    }
    &:last-child {
      border-radius: 0 6px 6px 0;
    }
    .inside {
      font-size: 12px;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      padding: 0 2px;
    }
    .tooltip {
      position: absolute;
      bottom: calc(100% + 4px);
      left: 50%;
      transform: translateX(-50%);
      font-size: 12px;
      font-weight: 500;
      white-space: nowrap;
      pointer-events: none;
      color: var(--accent);
    }
    &.system {
      --accent: #ffca28;
      color: #5d4037;
    }
    &.app {
      --accent: #66bb6a;
      color: #ffffff;
      .tooltip, .inside {
        font-weight: 900
      }
    }
    &.free {
      flex-grow: 1;
      color: #616161;
    }
  }
  .labels {
    display: flex;
    justify-content: space-between;
    font-size: 13px;
    .total {
      color: var(--c-t7a);
    }
    .free {
      font-weight: bold;
      color: var(--c-t0);
    }
  }
}
// Footer
footer {
  .sitename {
    margin-bottom: 8px;
    display: flex;
    justify-content: center;
    align-items: center;
    gap: 8px;
    font-size: 14px;
    h1 {
      font-size: 20px;
      font-weight: 100;
    }
    .icon-bg {
      background-image: url('/assets/icon/maskable.svg');
      height: 32px;
      width: 32px;
      border-radius: 10px;
      //background-position: center;
      //background-size: 115%;
    }
  }
  .buildinfo {
    color: var(--c-t7a);
    font-size: 14px;
    display: flex;
    justify-content: center;
    gap: 8px;
    align-items: center;
    * {
      text-wrap: nowrap;
    }
    a {
      color: inherit;
      text-decoration: unset;
      &:hover {
        text-decoration: underline;
      }
    }
  }
  .links-place {
    display: flex;
    justify-content: center;
    align-items: center;
    flex-wrap: wrap;
    gap: 16px;
    a {
      color: var(--c-a5);
      text-decoration: unset;
      display: flex;
      justify-content: center;
      align-items: center;
      height: 24px;
      padding: 0 6px;
      font-size: 14px;
      &:hover {
        text-decoration: underline;
      }
    }
  }
}

// Sidebar menu logic
.sidebar.opened {
    left: 0;
    opacity: 1;
  @media (max-width: 450px) {
    overflow: hidden; // hide scrollbars in fullscreen menu
  }
}
.sidebar.pinned {
  backdrop-filter: none;
  background: none;
}
// Bar for resizing the sidebar
.sidebar .resizer {
  cursor: col-resize;
  height: 100%;
  display: flex;
  display: none;
  align-items:     center;
  justify-content: center;
  @media (max-width: 450px) {
    display: none;
  }
  .bar {
    height: 20%;
    width:  7px;
    background: var(--c-b4);
    border-radius: 4px;
    transition: 0.2s;
  }
  &:hover  .bar {
    background: var(--c-t7);
  }
}
.sidebar:not(:hover) .resizer .bar {
  @media (hover: hover) {
    background-color: transparent;
  }
}
.sidebar--resize-active .resizer .bar {
  background: var(--c-t7);
  height: 65%;
}
</style>
