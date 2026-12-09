import { readonly, ref } from 'vue'

const storageKey = 'mtr-pack-studio:auto-camera-motion-blur'

function readSetting(): boolean {
  try {
    return globalThis.localStorage?.getItem(storageKey) !== 'false'
  } catch {
    return true
  }
}

const current = ref<boolean>(readSetting())
export const autoCameraMotionBlur = readonly(current)

export function setAutoCameraMotionBlur(enabled: boolean) {
  current.value = enabled
  try {
    globalThis.localStorage?.setItem(storageKey, enabled ? 'true' : 'false')
  } catch {
    // Keep the preference active for this session when storage is unavailable.
  }
}
