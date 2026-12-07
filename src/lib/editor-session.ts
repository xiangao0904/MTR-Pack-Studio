import { computed, onBeforeUnmount, onMounted, ref, watch, type Ref } from 'vue'
import { EditorHistory } from './editor-history.ts'
import { setMaterialProperties } from './model-material.ts'
import type { MaterialProperties, ModelLayer } from './projects'
import { SaveQueue } from './save-queue.ts'

type EditorDocument = { revision: number; name: string }
type HistoryDirection = 'undo' | 'redo'
type SaveStatus = 'saving' | 'saved' | 'failed'

interface EditorSessionOptions<T extends EditorDocument> {
  save: (snapshot: T) => Promise<T>
  changed: (saved: T) => void
  status: (status: SaveStatus) => void
  error: (cause: unknown) => void
  blocked: () => boolean
  historyEnabled?: () => boolean
  normalize?: (snapshot: T) => T
  operation?: () => Promise<void> | undefined
  beforeSave?: () => Promise<unknown>
  prepareRestore?: (restored: T, current: T) => void
  afterRestore: () => Promise<void>
}

export function useEditorSession<T extends EditorDocument>(
  document: Ref<T | undefined>,
  options: EditorSessionOptions<T>,
) {
  const history = new EditorHistory<T>({
    normalize: snapshot => options.normalize?.(snapshot) ?? { ...snapshot, revision: 0 },
  })
  const historyVersion = ref(0)
  const saveFailed = ref(false)
  let suppressed = false
  let timer: ReturnType<typeof setTimeout> | undefined
  let gesture: string | undefined
  let undoRedo: Promise<void> | undefined
  let queue = new SaveQueue(write)

  const historyEnabled = () => options.historyEnabled?.() ?? true
  const canUndo = computed(() => {
    void historyVersion.value
    return !!document.value && historyEnabled() && (history.canUndo || history.hasChanges(document.value))
  })
  const canRedo = computed(() => {
    void historyVersion.value
    return !!document.value && historyEnabled() && history.canRedo && !history.hasChanges(document.value)
  })

  function withoutTracking(action: () => void) {
    const old = suppressed
    suppressed = true
    try { action() } finally { suppressed = old }
  }

  function applyDocument(value: T) {
    withoutTracking(() => { document.value = value })
  }

  function resetHistory() {
    if (!document.value) return
    history.reset(document.value)
    historyVersion.value++
  }

  function record() {
    if (document.value && history.record(document.value)) historyVersion.value++
  }

  function reset(value: T) {
    cancelTimer()
    gesture = undefined
    queue = new SaveQueue(write)
    applyDocument(value)
    resetHistory()
    saveFailed.value = false
  }

  function report(cause: unknown) {
    saveFailed.value = true
    options.status('failed')
    options.error(cause)
  }

  function cancelTimer() {
    clearTimeout(timer)
    timer = undefined
  }

  function markDirty() {
    queue.markDirty()
    options.status('saving')
  }

  watch(document, () => {
    if (suppressed) return
    markDirty()
    cancelTimer()
    if (!gesture) timer = setTimeout(() => { void flush().catch(() => {}) }, 800)
  }, { deep: true, flush: 'sync' })

  async function write() {
    const current = document.value
    if (!current) return
    const activeQueue = queue
    const snapshot: T = JSON.parse(JSON.stringify(current))
    const saved = await options.save(snapshot)
    if (queue !== activeQueue || document.value !== current) return
    withoutTracking(() => { current.revision = saved.revision })
    options.changed(saved)
  }

  async function savePending() {
    await queue.flush()
    saveFailed.value = false
    options.status('saved')
  }

  async function flushEdits() {
    cancelTimer()
    gesture = undefined
    record()
    try {
      await options.beforeSave?.()
      await savePending()
    } catch (cause) {
      report(cause)
      throw cause
    }
  }

  async function flush() {
    const operation = options.operation?.()
    if (operation) await operation
    if (undoRedo) await undoRedo
    await flushEdits()
  }

  async function waitForIdle() {
    cancelTimer()
    await undoRedo
    await queue.waitForIdle()
  }

  function travelHistory(direction: HistoryDirection) {
    if (options.blocked() || !historyEnabled()) return
    if (!undoRedo && !(direction === 'undo' ? canUndo.value : canRedo.value)) return
    cancelTimer()
    gesture = undefined
    const request = (undoRedo ?? Promise.resolve()).then(async () => {
      await options.beforeSave?.()
      await queue.waitForIdle()
      const current = document.value
      if (!current) return
      const restored = history[direction](current)
      historyVersion.value++
      if (!restored) return
      restored.revision = current.revision
      options.prepareRestore?.(restored, current)
      applyDocument(restored)
      markDirty()
      await options.afterRestore()
      await savePending()
    }).catch(report).finally(() => {
      if (undoRedo === request) undoRedo = undefined
    })
    undoRedo = request
    return request
  }

  function editMaterial(layer: ModelLayer, materialId: string, properties: MaterialProperties, commit = true) {
    const key = JSON.stringify([layer.id, materialId])
    if (gesture !== key) {
      record()
      gesture = key
    }
    setMaterialProperties(layer, materialId, properties)
    if (commit) void flushEdits().catch(() => {})
  }

  function historyShortcut(event: KeyboardEvent) {
    if (event.defaultPrevented || !(event.ctrlKey || event.metaKey) || event.altKey || options.blocked()) return
    const key = event.key.toLowerCase()
    if (key !== 'z' && key !== 'y') return
    const target = event.target instanceof HTMLElement ? event.target : undefined
    if (target?.closest('input,textarea,select,[contenteditable]:not([contenteditable="false"])')) {
      if (!target.closest('.material-editor, [data-editor-history]')) return
      // Let the input handle undo while the user is typing an uncommitted number.
      if (target instanceof HTMLInputElement && target.dataset.editorHistoryValue !== undefined &&
          target.value !== target.dataset.editorHistoryValue) return
    }
    event.preventDefault()
    void travelHistory(key === 'y' || event.shiftKey ? 'redo' : 'undo')
  }

  onMounted(() => window.addEventListener('keydown', historyShortcut))
  onBeforeUnmount(() => {
    window.removeEventListener('keydown', historyShortcut)
    cancelTimer()
    if (gesture) void flushEdits().catch(() => {})
  })

  return {
    canUndo, canRedo, saveFailed, applyDocument, reset, resetHistory, record, report,
    flush, flushEdits, waitForIdle, travelHistory, editMaterial,
  }
}

export function useModelSelection() {
  const selectedLayerId = ref('')
  const selectedPartId = ref('')
  const selectedInstanceKey = ref('')
  watch(selectedLayerId, () => {
    selectedPartId.value = ''
    selectedInstanceKey.value = ''
  }, { flush: 'sync' })

  function selectModel(layerId: string, partId = '', instanceKey = '') {
    selectedLayerId.value = layerId
    selectedPartId.value = partId
    selectedInstanceKey.value = instanceKey
  }

  return { selectedLayerId, selectedPartId, selectedInstanceKey, selectModel }
}
