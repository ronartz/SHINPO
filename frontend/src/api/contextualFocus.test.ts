import test from 'node:test'
import assert from 'node:assert/strict'
import {
  buildStudyResourceRequest,
  createStudyResource,
  deleteStudyResource,
  getContextualFocusStatus,
  getOpenableResourceUrl,
  getStudyResources,
  normalizeStudyResourceList,
  normalizeContextualFocusStatus,
  normalizeLocalBrowserCompanionStatus,
  updateStudyFocusMode,
  validateStudyResourceDraft,
} from './contextualFocus.ts'
import type { StudyResource, StudyResourceDraft } from './contextualFocus.ts'

const baseDraft: StudyResourceDraft = {
  missionId: 8,
  resourceType: 'WEBSITE',
  matchType: 'EXACT',
  disposition: 'APPROVED',
  destination: 'https://docs.rs/tauri/latest/tauri/',
}

function resource(overrides: Partial<StudyResource> = {}): StudyResource {
  return {
    id: 1,
    userId: 4,
    missionId: 8,
    focusSessionId: null,
    resourceType: 'WEBSITE',
    matchType: 'EXACT',
    disposition: 'APPROVED',
    breakOnly: false,
    destination: 'https://docs.rs/tauri',
    canonicalDestination: 'https://docs.rs/tauri',
    displayName: 'Rust Documentation',
    expiresAt: null,
    createdAt: '2026-10-16T10:00:00Z',
    updatedAt: '2026-10-16T10:00:00Z',
    ...overrides,
  }
}

test('contextual Focus resource validation is scope-aware and resists lookalike hosts', () => {
  assert.equal(validateStudyResourceDraft(baseDraft), null)
  assert.equal(validateStudyResourceDraft({
    ...baseDraft,
    matchType: 'DOMAIN',
    destination: 'docs.rs',
  }), null)
  assert.equal(validateStudyResourceDraft({
    ...baseDraft,
    matchType: 'DOMAIN',
    destination: 'https://docs.rs/',
  }), null)
  assert.match(validateStudyResourceDraft({
    ...baseDraft,
    matchType: 'DOMAIN',
    destination: 'https://docs.rs/reference',
  }) ?? '', /exact domain/)

  assert.match(validateStudyResourceDraft({
    ...baseDraft,
    resourceType: 'YOUTUBE_VIDEO',
    destination: 'https://youtube.com.evil.example/watch?v=trusted-looking',
  }) ?? '', /YouTube video/)

  assert.match(validateStudyResourceDraft({
    ...baseDraft,
    resourceType: 'DISCORD_CHANNEL',
    matchType: 'BROWSER_CHANNEL',
    destination: 'https://discord.com.evil.example/channels/123/456',
  }) ?? '', /discord\.com/)

  assert.match(validateStudyResourceDraft({
    ...baseDraft,
    matchType: 'URL_PATTERN',
    destination: 'https://*.example.com/course/*',
  }) ?? '', /Wildcards are allowed only after the hostname/)

  assert.match(validateStudyResourceDraft({
    ...baseDraft,
    missionId: undefined,
    resourceType: 'DESKTOP_PROCESS',
    matchType: 'PROCESS',
    destination: 'code',
  }) ?? '', /task or active Focus session/)

  assert.match(validateStudyResourceDraft({
    ...baseDraft,
    resourceType: 'DESKTOP_PROCESS',
    matchType: 'PROCESS',
    destination: 'code',
  }) ?? '', /active Focus session/)
})

test('study resource API responses must be arrays so malformed success payloads cannot crash Focus', () => {
  assert.deepEqual(normalizeStudyResourceList([]), [])
  assert.deepEqual(normalizeStudyResourceList([resource()]), [resource()])
  assert.throws(() => normalizeStudyResourceList(null), /invalid list/)
  assert.throws(() => normalizeStudyResourceList({ resources: [] }), /invalid list/)
})

test('temporary resource request uses the selected scope and produces a bounded expiry', () => {
  const request = buildStudyResourceRequest({
    ...baseDraft,
    missionId: undefined,
    focusSessionId: 21,
    resourceType: 'TEMPORARY_SITE',
    displayName: 'Temporary API reference',
    durationMinutes: 5,
  }, Date.parse('2026-10-16T10:00:00Z'))

  assert.equal(request.focusSessionId, 21)
  assert.equal(request.missionId, undefined)
  assert.equal(request.displayName, 'Temporary API reference')
  assert.equal(request.expiresAt, '2026-10-16T10:05:00.000Z')
})

test('break-only permissions are session scoped and remain distinct from study approvals', () => {
  const request = buildStudyResourceRequest({
    focusSessionId: 21,
    resourceType: 'WEBSITE',
    matchType: 'DOMAIN',
    disposition: 'APPROVED',
    breakOnly: true,
    destination: 'game.example',
  })
  assert.equal(request.breakOnly, true)
  assert.match(validateStudyResourceDraft({ ...baseDraft, breakOnly: true }) ?? '', /scoped to a Focus session/)
  assert.match(validateStudyResourceDraft({
    focusSessionId: 21,
    resourceType: 'WEBSITE',
    matchType: 'DOMAIN',
    disposition: 'BLOCKED',
    breakOnly: true,
    destination: 'game.example',
  }) ?? '', /must be approved/)
})

test('coverage normalization never upgrades absent status to connected', () => {
  const degraded = normalizeContextualFocusStatus({}, 11)
  assert.equal(degraded.sessionId, 11)
  assert.equal(degraded.browserCompanion.state, 'DISCONNECTED')
  assert.equal(degraded.browserCompanion.adapterCoverage, 'NONE')
  assert.equal(degraded.nativeShield.state, 'UNAVAILABLE')

  const limited = normalizeContextualFocusStatus({
    sessionId: 11,
    sessionStatus: 'ACTIVE',
    mode: 'PROTECTED',
    policyRevision: 7,
    browserCompanion: {
      state: 'CONNECTED',
      adapterCoverage: 'LIMITED',
      adapterName: 'Discord browser routes',
      detail: 'Desktop channels are not visible.',
    },
    nativeShield: { state: 'CONNECTED', detail: 'Paired desktop service' },
    restrictions: [resource({ id: 9, disposition: 'BLOCKED' })],
  }, 11)

  assert.equal(limited.browserCompanion.state, 'CONNECTED')
  assert.equal(limited.browserCompanion.adapterCoverage, 'LIMITED')
  assert.equal(limited.mode, 'PROTECTED')
  assert.equal(limited.restrictions.length, 1)
})

test('local Browser Companion status preserves live connected and disconnected transitions', () => {
  assert.deepEqual(normalizeLocalBrowserCompanionStatus({
    paired: true,
    connected: true,
    state: 'CONNECTED',
    detail: 'Both sides checked in.',
  }), {
    state: 'CONNECTED',
    adapterCoverage: 'FULL',
    adapterName: 'Native messaging',
    detail: 'Both sides checked in.',
  })
  assert.deepEqual(normalizeLocalBrowserCompanionStatus({
    paired: true,
    connected: false,
    state: 'DISCONNECTED',
    detail: 'Browser heartbeat expired.',
  }), {
    state: 'DISCONNECTED',
    adapterCoverage: 'LIMITED',
    adapterName: 'Native messaging',
    detail: 'Browser heartbeat expired.',
  })
})

test('open-resource helper permits http(s) only and excludes process rules', () => {
  assert.equal(
    getOpenableResourceUrl(resource({ matchType: 'DOMAIN', canonicalDestination: 'docs.rs' })),
    'https://docs.rs/',
  )
  assert.equal(
    getOpenableResourceUrl(resource({
      resourceType: 'YOUTUBE_VIDEO',
      canonicalDestination: 'youtube:video:dQw4w9WgXcQ',
    })),
    'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
  )
  assert.equal(
    getOpenableResourceUrl(resource({
      resourceType: 'YOUTUBE_PLAYLIST',
      canonicalDestination: 'youtube:playlist:PL1234567890',
    })),
    'https://www.youtube.com/playlist?list=PL1234567890',
  )
  assert.equal(
    getOpenableResourceUrl(resource({
      resourceType: 'DISCORD_CHANNEL',
      matchType: 'BROWSER_CHANNEL',
      canonicalDestination: 'discord:channel:123456/987654',
    })),
    'https://discord.com/channels/123456/987654',
  )
  assert.equal(
    getOpenableResourceUrl(resource({
      canonicalDestination: 'javascript:alert(1)',
      destination: 'javascript:alert(1)',
    })),
    null,
  )
  assert.equal(
    getOpenableResourceUrl(resource({
      resourceType: 'DESKTOP_PROCESS',
      matchType: 'PROCESS',
      canonicalDestination: 'code',
      destination: 'code',
    })),
    null,
  )
})

const storage = new Map<string, string>()
globalThis.window = globalThis as unknown as Window & typeof globalThis
globalThis.localStorage = {
  getItem: (key: string) => storage.get(key) ?? null,
  setItem: (key: string, value: string) => { storage.set(key, String(value)) },
  removeItem: (key: string) => { storage.delete(key) },
  clear: () => { storage.clear() },
  length: 0,
  key: () => null,
} as unknown as Storage

test('contextual Focus API client uses the authenticated contract', async (t) => {
  const originalFetch = globalThis.fetch
  storage.set('shinpo_access_token', 'contextual-test-token')

  t.after(() => {
    globalThis.fetch = originalFetch
    storage.clear()
  })

  await t.test('lists scoped resources with query parameters', async () => {
    let capturedUrl = ''
    globalThis.fetch = (async (input: RequestInfo | URL) => {
      capturedUrl = String(input)
      return new Response('[]', { status: 200, headers: { 'Content-Type': 'application/json' } })
    }) as typeof fetch

    await getStudyResources({ missionId: 8, sessionId: 11 })
    const url = new URL(capturedUrl, 'http://local.test')
    assert.equal(url.pathname, '/api/contextual-focus/resources')
    assert.equal(url.searchParams.get('missionId'), '8')
    assert.equal(url.searchParams.get('sessionId'), '11')
  })

  await t.test('creates and deletes resources with bearer authentication', async () => {
    const calls: Array<{ url: string; init?: RequestInit }> = []
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      calls.push({ url: String(input), init })
      if (init?.method === 'DELETE') return new Response(null, { status: 204 })
      return new Response(JSON.stringify(resource()), {
        status: 201,
        headers: { 'Content-Type': 'application/json' },
      })
    }) as typeof fetch

    await createStudyResource(buildStudyResourceRequest(baseDraft))
    await deleteStudyResource(1)

    assert.match(calls[0].url, /\/api\/contextual-focus\/resources$/)
    assert.equal(calls[0].init?.method, 'POST')
    assert.equal((calls[0].init?.headers as Record<string, string>).Authorization, 'Bearer contextual-test-token')
    assert.equal(JSON.parse(String(calls[0].init?.body)).matchType, 'EXACT')
    assert.match(calls[1].url, /\/api\/contextual-focus\/resources\/1$/)
    assert.equal(calls[1].init?.method, 'DELETE')
  })

  await t.test('updates mode and reads honest status', async () => {
    const calls: Array<{ url: string; init?: RequestInit }> = []
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      calls.push({ url: String(input), init })
      return new Response(JSON.stringify({
        sessionId: 11,
        sessionStatus: 'ACTIVE',
        mode: 'STRICT',
        policyRevision: 8,
        browserCompanion: { state: 'DISCONNECTED', adapterCoverage: 'NONE' },
        nativeShield: { state: 'CONNECTED' },
        restrictions: [],
      }), { status: 200, headers: { 'Content-Type': 'application/json' } })
    }) as typeof fetch

    const changed = await updateStudyFocusMode(11, 'STRICT')
    const status = await getContextualFocusStatus(11)

    assert.match(calls[0].url, /\/api\/contextual-focus\/sessions\/11\/mode$/)
    assert.equal(calls[0].init?.method, 'PATCH')
    assert.deepEqual(JSON.parse(String(calls[0].init?.body)), { mode: 'STRICT' })
    assert.match(calls[1].url, /\/api\/contextual-focus\/status\?sessionId=11$/)
    assert.equal(changed.mode, 'STRICT')
    assert.equal(status.browserCompanion.state, 'DISCONNECTED')
  })
})

test('standalone contextual status distinguishes saved pairing from live connection', async () => {
  const originalWindow = Object.getOwnPropertyDescriptor(globalThis, 'window')
  const originalFetch = globalThis.fetch
  const tauriWindow = window as unknown as { __TAURI_INTERNALS__?: { invoke: (cmd: string) => Promise<unknown> } }
  const previousBridge = tauriWindow.__TAURI_INTERNALS__
  let fetchCalled = false
  storage.clear()
  storage.set('shinpo_local_vault_account', 'disposable-user')
  tauriWindow.__TAURI_INTERNALS__ = { invoke: async (cmd) => {
    if (cmd === 'browser_companion_local_status') return { paired: true, state: 'PAIRED', detail: 'Saved locally; live connection not verified.' }
    if (cmd === 'local_sync_browser_policy') return { status: 'ACTIVE', mode: 'PROTECTED', policyVersion: 4 }
    if (cmd === 'local_get_study_resources') return []
    if (cmd === 'local_set_browser_focus_mode') return undefined
    throw new Error(`Unexpected native command: ${cmd}`)
  } }
  globalThis.fetch = async () => { fetchCalled = true; throw new Error('standalone status attempted HTTP') }
  try {
    const status = await getContextualFocusStatus(12)
    assert.equal(status.browserCompanion.state, 'DISCONNECTED')
    assert.equal(status.browserCompanion.adapterCoverage, 'LIMITED')
    assert.equal(status.browserCompanion.detail, 'Saved locally; live connection not verified.')
    assert.equal(fetchCalled, false)
  } finally {
    storage.clear()
    globalThis.fetch = originalFetch
    if (previousBridge) tauriWindow.__TAURI_INTERNALS__ = previousBridge
    else delete tauriWindow.__TAURI_INTERNALS__
    if (originalWindow) Object.defineProperty(globalThis, 'window', originalWindow)
  }
})
