import test from 'node:test'
import assert from 'node:assert/strict'
import { computed } from 'vue'

test('language defaults to English, updates translations reactively and survives a reload', async t => {
  let saved = 'unsupported-language'
  const originalStorage = Object.getOwnPropertyDescriptor(globalThis, 'localStorage')
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: {
      getItem: () => saved,
      setItem: (_, value) => { saved = value },
    },
  })
  t.after(() => {
    if (originalStorage) Object.defineProperty(globalThis, 'localStorage', originalStorage)
    else delete globalThis.localStorage
  })

  const i18n = await import('../src/i18n/index.ts')
  const heading = computed(() => i18n.t('settings'))

  assert.equal(i18n.locale.value, 'en')
  assert.equal(heading.value, 'Settings')

  i18n.setLocale('zh-CN')
  assert.equal(heading.value, '设置')
  assert.equal(saved, 'zh-CN')

  const reloaded = await import('../src/i18n/index.ts?reload')
  assert.equal(reloaded.locale.value, 'zh-CN')
  assert.equal(reloaded.t('home'), '首页')

  reloaded.setLocale('en')
  assert.equal(reloaded.t('home'), 'Home')
  assert.equal(saved, 'en')
})
