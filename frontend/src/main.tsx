import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import '@fontsource/ubuntu/300.css'
import '@fontsource/ubuntu/400.css'
import '@fontsource/ubuntu/400-italic.css'
import '@fontsource/ubuntu/500.css'
import '@fontsource/ubuntu/700.css'
import '@fontsource/ubuntu/700-italic.css'
import './index.css'
import { PlatformRoot } from './platform'
import { ErrorBoundary } from './components/common/ErrorBoundary'
import { initInteractiveButtonEngine } from './utils/interactiveButtonListener'
import { disableAccidentalZoom } from './utils/disableAccidentalZoom'
import { readAuroraPreference } from './utils/brandPreference'

initInteractiveButtonEngine()
disableAccidentalZoom()

const params = new URLSearchParams(window.location.search)
let savedTheme: string | null = null
try {
  savedTheme = localStorage.getItem('shinpo_theme')
} catch {
  // Theme selection still works from URL parameters when storage is unavailable.
}
const isAurora = readAuroraPreference()
const isLight = params.get('theme') === 'light' || (params.get('theme') !== 'dark' && savedTheme === 'light')
document.documentElement.setAttribute('data-brand', isAurora ? 'aurora' : 'classic')
document.documentElement.setAttribute('data-theme', isLight ? 'light' : 'dark')

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <ErrorBoundary>
      <PlatformRoot />
    </ErrorBoundary>
  </StrictMode>,
)
