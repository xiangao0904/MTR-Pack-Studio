<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { Pause, Play } from '@lucide/vue'
import { t } from '../i18n'
import {
  clampDoorProgress, doorOffset, doorPresets,
  type DoorAnimation, type DoorDirection, type DoorPreset, type DoorPreviewOffset, type DoorPreviewTarget, type DoorSide,
} from '../lib/door-preview'
import type { ModelLayer } from '../lib/projects'

const props = defineProps<{
  active: boolean
  carriageId: string
  target?: DoorPreviewTarget
  layers: Pick<ModelLayer, 'id' | 'assetId' | 'doorAnimations'>[]
}>()
const emit = defineEmits<{
  offsets: [value: DoorPreviewOffset[]]
  update: [target: DoorPreviewTarget, changes: Partial<DoorAnimation> | null]
}>()
const direction = ref<DoorDirection>('opening')
const side = ref<DoorSide | 'both'>('both')
const progress = ref(0)
const playing = ref(false)
let frame: number | undefined
const durationMs = 3200

function targetKey(target: DoorPreviewTarget) {
  return JSON.stringify([target.layerId, target.assetId, ...[...target.partIds].sort()])
}

const selectedKey = computed(() => props.target ? targetKey(props.target) : undefined)
const selectedDoor = computed(() => {
  const target = props.target
  if (!target) return
  const layer = props.layers.find(layer => layer.id === target.layerId && layer.assetId === target.assetId)
  return target.partIds.map(id => layer?.doorAnimations?.[id]).find(door => door !== undefined)
})
const offsets = computed<DoorPreviewOffset[]>(() => {
  if (!props.active) return []
  return props.layers.flatMap(layer => Object.entries(layer.doorAnimations ?? {})
    .filter(([, door]) => side.value === 'both' || side.value === door.side)
    .map(([partId, door]) => ({
      layerId: layer.id,
      assetId: layer.assetId,
      partIds: [partId],
      ...doorOffset(door.preset, direction.value, door.side, progress.value, door.outward, door.longitudinal),
    })))
})
watch(offsets, value => emit('offsets', value), { immediate: true })

function updateDoor(changes: Partial<DoorAnimation> | null) {
  if (props.target) emit('update', props.target, changes)
}

function stop() {
  if (frame !== undefined) cancelAnimationFrame(frame)
  frame = undefined
  playing.value = false
}

function togglePlayback() {
  if (playing.value) { stop(); return }
  const opening = direction.value === 'opening'
  if (progress.value === (opening ? 1 : 0)) progress.value = opening ? 0 : 1
  const initial = progress.value
  const started = performance.now()
  playing.value = true
  function tick(now: number) {
    const elapsed = (now - started) / durationMs
    progress.value = clampDoorProgress(initial + (opening ? elapsed : -elapsed))
    if (progress.value === (opening ? 1 : 0)) stop()
    else frame = requestAnimationFrame(tick)
  }
  frame = requestAnimationFrame(tick)
}

function scrub(event: Event, commit = false) {
  stop()
  const field = event.target as HTMLInputElement
  if (Number.isFinite(field.valueAsNumber)) progress.value = clampDoorProgress(field.valueAsNumber)
  if (commit) field.value = String(progress.value)
}

function updateDistance(field: 'outward' | 'longitudinal', event: Event) {
  const input = event.target as HTMLInputElement
  if (!Number.isFinite(input.valueAsNumber)) {
    input.value = String(selectedDoor.value?.[field] ?? '')
    return
  }
  const distance = field === 'outward' ? Math.max(0, input.valueAsNumber) : input.valueAsNumber
  input.value = String(distance)
  updateDoor({ [field]: distance })
}

watch(direction, stop)
watch(() => props.active, active => { if (!active) stop() })
watch(() => props.carriageId, () => { stop(); progress.value = 0 })
onBeforeUnmount(stop)
</script>

<template>
  <section v-show="active" class="door-panel" :aria-label="t('animationMode')">
    <div class="door-playback">
      <header class="door-heading">
        <h2>{{ t('doorPreview') }}</h2>
        <button type="button" class="door-play" @click="togglePlayback">
          <component :is="playing ? Pause : Play" :size="15" />
          {{ t(playing ? 'pauseAnimation' : 'playAnimation') }}
        </button>
      </header>
      <div class="door-progress">
        <span aria-hidden="true">0</span>
        <input :aria-label="t('doorProgress')" type="range" min="0" max="1" step="0.001" :value="progress" @input="scrub($event)" />
        <span aria-hidden="true">1</span>
        <input :aria-label="t('doorProgressValue')" type="number" min="0" max="1" step="0.01" :value="Number(progress.toFixed(3))" @focus="stop" @input="scrub($event)" @change="scrub($event, true)" @keydown.enter.prevent="scrub($event, true)" />
      </div>
      <div class="door-toolbar">
        <label><span>{{ t('doorDirection') }}</span>
          <select v-model="direction" :aria-label="t('doorDirection')">
            <option value="opening">{{ t('doorOpening') }}</option>
            <option value="closing">{{ t('doorClosing') }}</option>
          </select>
        </label>
        <label><span>{{ t('doorPreviewSide') }}</span>
          <select v-model="side" :aria-label="t('doorPreviewSide')">
            <option value="both">{{ t('doorBothSides') }}</option>
            <option value="left">{{ t('left') }}</option>
            <option value="right">{{ t('right') }}</option>
          </select>
        </label>
      </div>
      <p>{{ t('doorPlaybackHint') }}</p>
    </div>
    <div class="door-settings">
      <header class="door-heading">
        <h2>{{ t('objectAnimation') }}</h2>
      </header>
      <section v-if="target" :key="selectedKey" class="object-animation" data-editor-history>
        <p class="object-name">{{ target.name }}</p>
        <label>{{ t('animationType') }}
          <select :value="selectedDoor ? 'door' : 'none'" @change="updateDoor(($event.target as HTMLSelectElement).value === 'door' ? {} : null)">
            <option value="none">{{ t('animationNone') }}</option>
            <option value="door">{{ t('animationDoor') }}</option>
          </select>
        </label>
        <template v-if="selectedDoor">
          <label>{{ t('enableMtr3DoorAnimation') }}
            <input type="checkbox" :checked="selectedDoor.mtr3Enabled" @change="updateDoor({ mtr3Enabled: ($event.target as HTMLInputElement).checked })" />
          </label>
          <label>{{ t('doorSide') }}<select :value="selectedDoor.side" @change="updateDoor({ side: ($event.target as HTMLSelectElement).value as DoorSide })"><option value="left">{{ t('left') }}</option><option value="right">{{ t('right') }}</option></select></label>
          <label>{{ t('preset') }}<select :value="selectedDoor.preset" @change="updateDoor({ preset: ($event.target as HTMLSelectElement).value as DoorPreset })"><option v-for="preset in doorPresets" :key="preset" :value="preset">{{ t(preset) }}</option></select></label>
          <label v-if="selectedDoor.preset === 'plugFast' || selectedDoor.preset === 'plugSlow'">{{ t('doorOutward') }}<input type="number" step="0.01" min="0" :value="selectedDoor.outward" :data-editor-history-value="selectedDoor.outward" @change="updateDistance('outward', $event)" /></label>
          <label>{{ t('doorTravel') }}<input type="number" step="0.01" :value="selectedDoor.longitudinal" :data-editor-history-value="selectedDoor.longitudinal" @change="updateDistance('longitudinal', $event)" /></label>
        </template>
      </section>
      <p v-else>{{ t('selectAnimationObject') }}</p>
    </div>
  </section>
</template>

<style scoped>
.door-panel{min-height:0;overflow:auto;color:var(--e-text);font-size:12px}
.door-playback{padding:12px 13px 14px;border-bottom:1px solid var(--e-border)}
.door-heading{display:flex;align-items:center;justify-content:space-between;gap:10px}
.door-heading h2{margin:0;color:var(--e-text);font-size:12px;font-weight:600}
.door-toolbar,.door-progress{display:grid;gap:8px;align-items:center}
.door-toolbar{grid-template-columns:repeat(2,minmax(0,1fr));margin-top:12px}
.door-toolbar label{display:grid;min-width:0;gap:5px;color:var(--e-muted)}
.door-progress{grid-template-columns:auto minmax(0,1fr) auto 60px;margin-top:10px;color:var(--e-muted);font-variant-numeric:tabular-nums}
.door-panel input,.door-panel select{box-sizing:border-box;width:100%;min-width:0;min-height:32px;padding:5px 7px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-bg);color:var(--e-text);font:inherit}
.door-panel button{display:inline-flex;align-items:center;justify-content:center;gap:6px;min-height:32px;padding:0 8px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-raised);color:var(--e-text);font:inherit}
.door-panel button:hover{background:var(--e-hover)}
.door-progress input[type=range]{min-height:24px;padding:0;border:0;background:transparent;accent-color:#b6bfd3}
.door-panel button:focus-visible,.door-panel input:focus-visible,.door-panel select:focus-visible{outline:1px solid #b6bfd3;outline-offset:1px}
.door-settings{padding:12px 13px}
.door-panel p{margin:9px 0 0;color:var(--e-muted);line-height:1.5}
.object-animation{display:grid;gap:8px}
.object-animation .object-name{color:var(--e-text);overflow-wrap:anywhere}
.object-animation label{display:grid;grid-template-columns:minmax(78px,1fr) minmax(0,1.5fr);gap:8px;align-items:center;color:var(--e-muted)}
.object-animation input[type=checkbox]{width:16px;height:16px;min-height:0;margin:0;padding:0;accent-color:#b6bfd3}
</style>
