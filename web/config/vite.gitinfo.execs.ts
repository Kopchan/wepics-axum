import { execSync } from 'node:child_process'

export const getGitInfo = () => {
  try {
    const hash = execSync('git rev-parse --short HEAD').toString().trim()
    const date = execSync('git log -1 --format=%cd --date=iso').toString().trim()
    return { hash, date }
  } catch {
    // Fallback when building outside a Git repository (for example, in Docker without .git)
    console.warn('Cannot get a git data for footer inforamtion')
    return { hash: 'unknown', date: new Date().toISOString() }
  }
}

export default getGitInfo
