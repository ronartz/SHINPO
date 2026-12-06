const BRAND_STORAGE_KEY = 'shinpo_v2_preview'
const BRAND_PREFERENCE_VERSION_KEY = 'shinpo_brand_preference_version'
const CURRENT_BRAND_PREFERENCE_VERSION = '2'

/**
 * Resolve the saved visual identity. Older builds automatically persisted
 * Aurora as the default, so an unversioned preference is migrated to Classic.
 */
export function readAuroraPreference(): boolean {
  if (typeof window === 'undefined') return false

  const requested = new URLSearchParams(window.location.search).get('v2')
  if (requested === 'true') return true
  if (requested === 'false') return false

  try {
    const saved = localStorage.getItem(BRAND_STORAGE_KEY)
    const version = localStorage.getItem(BRAND_PREFERENCE_VERSION_KEY)
    if (version !== CURRENT_BRAND_PREFERENCE_VERSION) {
      localStorage.setItem(BRAND_STORAGE_KEY, 'false')
      localStorage.setItem(BRAND_PREFERENCE_VERSION_KEY, CURRENT_BRAND_PREFERENCE_VERSION)
      return false
    }
    return saved === 'true'
  } catch {
    return false
  }
}

export function saveAuroraPreference(isAurora: boolean): void {
  try {
    localStorage.setItem(BRAND_STORAGE_KEY, String(isAurora))
    localStorage.setItem(BRAND_PREFERENCE_VERSION_KEY, CURRENT_BRAND_PREFERENCE_VERSION)
  } catch {
    // Keep the in-memory theme usable when local storage is unavailable.
  }
}
