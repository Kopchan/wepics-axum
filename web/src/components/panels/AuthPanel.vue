<script setup lang="ts">
import { ref, watch } from 'vue'
import { BtnRadios } from '@/components/ui'
import { useAuthStore, type LoginPayload, type SignupPayload } from '@/stores'
import { InputFormItem } from '@/components/form'
import type { FetchErrorPayload } from '@/helpers'

const isFetching = ref(false)  // "Loading" status
const mode = ref<'login' | 'signup'>('login')  // Mode
const form = ref<Partial<SignupPayload & LoginPayload>>({})  // Submitted data
const error = ref<FetchErrorPayload | null>(null)  // Loading error

// Store with login/signup functions
const auth = useAuthStore()

// Login/signup function
const authorize = () => {
  isFetching.value = true
  error.value = null

  // Select login/signup
  ;(auth[mode.value])(form.value as SignupPayload & LoginPayload)
    .catch(err => error.value = err)

  isFetching.value = false
}

// Watch mode and form data, clear the error on change
watch(
  [mode, form],
  () => error.value = null,
  { deep: true }
)
</script>

<template>
  <div class="outer">
    <!-- Mode selector -->
    <BtnRadios name="mode" v-model="mode" :options="{login: 'Log In', signup: 'Sign Up'}"/>

    <!-- Login form -->
    <form @submit.prevent="authorize" v-if="mode == 'login'">
      <InputFormItem     v-model="form" :error="error" name="login" label="Login"/>
      <InputFormItem     v-model="form" :error="error" name="password" label="Password" type="password"/>
      <button class="btn" :disable="isFetching">Enter</button>
      <!-- Error window -->
      <div class="error" v-if="error">
        <p v-if="error.status == 401">Login and/or password not correct</p>
        <p v-else>Authorization failed</p>
      </div>
    </form>
    
    <!-- Signup form -->
    <form @submit.prevent="authorize" v-else>
      <InputFormItem     v-model="form" :error="error" name="nickname" label="Nickname"/>
      <InputFormItem     v-model="form" :error="error" name="login" label="Login"/>
      <InputFormItem     v-model="form" :error="error" name="password" label="Password" type="password"/>
      <button class="btn" :disable="isFetching">Create</button>
      <!-- Error window -->
      <div class="error" v-if="error">
        <template v-if="error.status == 422">
          <p>Request validation error</p>
        </template>
        <p v-else>Registration failed</p>
      </div>
    </form>
  </div>
</template>

<style lang="scss" scoped>
.outer {
  width: 250px;
  display: flex;
  flex-direction: column;
  gap: 12px
}
button {
  background-color: var(--c-b0a);
}
form {
  display: flex;
  flex-direction: column;
}
.error {
  background-color: #a004;
  padding: 10px;
  border-radius: var(--border-r);
  margin-top: 10px;
}
form .btn {
  margin: 10px 0;
}
</style>
