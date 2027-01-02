import { defineStore } from 'pinia'
import { fetchWrapper, storageWrapper } from '@/helpers'
import { urls, type AuthUser } from '@/api'

export interface SignupPayload {
  nickname: string
  login: string
  password: string
}

export interface LoginPayload {
  login: string
  password: string
}

export const useAuthStore = defineStore('auth', () => {
  // User info in localStorage
  const user = storageWrapper<AuthUser>('user')

  // Signup
  async function signup({ nickname, login, password }: SignupPayload): Promise<void> {
    const response = await fetchWrapper
      .post<AuthUser>(urls.authSignUp(), { nickname, login, password })

    user.token = response.token
    user.isAdmin = false
    user.nickname = nickname
  }

  // Login
  async function login({ login, password }: LoginPayload): Promise<void> {
    const res = await fetchWrapper
      .post<AuthUser>(urls.authLogIn(), { login, password })

    user.token = res.token
    user.isAdmin = res.isAdmin ?? false
    user.nickname = res.nickname
  }

  // Logout
  async function logout(): Promise<void> {
    await fetch(urls.authLogOut(), {
      headers: { Authorization: `Bearer ${user.token}` },
    }).catch()
   
    for (const key in user)
      delete user[key as keyof AuthUser]
  }

  return { user, signup, login, logout }
})
