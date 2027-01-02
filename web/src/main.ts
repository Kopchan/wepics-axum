import './assets/main.scss'

import { createApp } from 'vue'
import { createPinia } from 'pinia'
import PrimeVue from 'primevue/config'

import App from './App.vue'
import router from './router'

const app = createApp(App)

app.use(createPinia())
app.use(router)
app.use(PrimeVue)

// First app render — after initial route resolves, so
// album requests immediately use the current address instead of `root`.
router.isReady().then(() => app.mount('#app'))
