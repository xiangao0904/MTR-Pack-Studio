import test from 'node:test'
import assert from 'node:assert/strict'

function stubStorage(t, getItem, setItem) {
  const original = Object.getOwnPropertyDescriptor(globalThis, 'localStorage')
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: { getItem, setItem },
  })
  t.after(() => {
    if (original) Object.defineProperty(globalThis, 'localStorage', original)
    else delete globalThis.localStorage
  })
}

test('automatic camera motion blur is on by default and persists opt-out', async t => {
  let saved = null
  stubStorage(t, () => saved, (_, value) => { saved = value })

  const settings = await import('../src/lib/camera-motion-settings.ts')
  assert.equal(settings.autoCameraMotionBlur.value, true)

  settings.setAutoCameraMotionBlur(false)
  assert.equal(settings.autoCameraMotionBlur.value, false)
  assert.equal(saved, 'false')

  const reloaded = await import('../src/lib/camera-motion-settings.ts?reload')
  assert.equal(reloaded.autoCameraMotionBlur.value, false)

  reloaded.setAutoCameraMotionBlur(true)
  assert.equal(reloaded.autoCameraMotionBlur.value, true)
  assert.equal(saved, 'true')
})

test('motion blur stays available for the session when storage is unavailable', async t => {
  stubStorage(t, () => { throw new Error('storage blocked') }, () => { throw new Error('storage blocked') })

  const settings = await import('../src/lib/camera-motion-settings.ts?unavailable')
  assert.equal(settings.autoCameraMotionBlur.value, true)
  assert.doesNotThrow(() => settings.setAutoCameraMotionBlur(false))
  assert.equal(settings.autoCameraMotionBlur.value, false)
})
