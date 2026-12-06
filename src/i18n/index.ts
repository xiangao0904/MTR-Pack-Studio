import { readonly, ref, watch } from 'vue'
import { en } from './en.ts'
import { zhCN } from './zh-CN.ts'

const messages = { en, 'zh-CN': zhCN }
export type MessageKey = keyof typeof en
export type Locale = keyof typeof messages

export const localeOptions = [
  { value: 'en', label: 'english' },
  { value: 'zh-CN', label: 'simplifiedChinese' },
] as const satisfies readonly { value: Locale; label: MessageKey }[]

const localeKey = 'mtr-pack-studio:locale'

function isLocale(value: unknown): value is Locale {
  return typeof value === 'string' && Object.hasOwn(messages, value)
}

function readLocale(): Locale {
  try {
    const saved = globalThis.localStorage?.getItem(localeKey)
    if (isLocale(saved)) return saved
  } catch {
    // The language can still be changed for this session when storage is unavailable.
  }
  return 'en'
}

const currentLocale = ref(readLocale())
export const locale = readonly(currentLocale)

watch(currentLocale, value => {
  if (typeof document !== 'undefined') document.documentElement.lang = value
}, { immediate: true, flush: 'sync' })

export function setLocale(value: Locale) {
  if (!isLocale(value)) return
  currentLocale.value = value
  try {
    globalThis.localStorage?.setItem(localeKey, value)
  } catch {
    // Keep the selection active for this session.
  }
}

export function t(key: MessageKey): string {
  return messages[locale.value][key] ?? en[key]
}
