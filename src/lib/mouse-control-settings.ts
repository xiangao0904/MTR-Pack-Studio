import { readonly, ref } from 'vue'

export type MouseControlMode = 'direct' | 'damping'
const storageKey = 'mtr-pack-studio:mouse-control-mode'

function readMode(): MouseControlMode {
  try {
    return globalThis.localStorage?.getItem(storageKey) === 'direct' ? 'direct' : 'damping'
  } catch {
    return 'damping'
  }
}

const currentMode = ref<MouseControlMode>(readMode())
export const mouseControlMode = readonly(currentMode)

export function setMouseControlMode(mode: MouseControlMode) {
  currentMode.value = mode
  try {
    globalThis.localStorage?.setItem(storageKey, mode)
  } catch {
    // Keep the selection active for this session when storage is unavailable.
  }
}
