// Helper function for creating a meta tag
const appendThemeMeta = (content: string, media?: string) => {
  const meta = document.createElement('meta')
  meta.name = 'theme-color'
  meta.content = content
  if (media) meta.media = media
  document.head.append(meta)
}

// Theme setup function
export const setupTheme = (theme: 'auto'|'light'|'dark') => {
  // Remove the old theme
  document.documentElement.classList.remove('light', 'dark')
  document.head.querySelectorAll('[name="theme-color"]')
    .forEach(el => el.remove())

  // Set the new theme
  switch (theme) {
  case 'light':
  case 'dark':
    // If dark or light
    document.documentElement.classList.add(theme)
    appendThemeMeta((theme === 'light') ? '#fff' : '#000')
    return
  case 'auto':
    // If automatic
    appendThemeMeta('#fff', '(prefers-color-scheme: light)')
    appendThemeMeta('#000', '(prefers-color-scheme: dark)')
    return
  }
}
