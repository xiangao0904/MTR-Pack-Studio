<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { Pause, Play, Plus, Trash2 } from '@lucide/vue'
import { t } from '../i18n'
import {
  clampDoorProgress, doorOffset, doorPresets,
  type DoorDirection, type DoorPreset, type DoorPreviewOffset, type DoorPreviewTarget, type DoorSide,
} from '../lib/door-preview'

interface DoorBinding extends DoorPreviewTarget {
  side: DoorSide
  preset: DoorPreset
  outward: number
  longitudinal: number
}

const props = defineProps<{
  active: boolean
  carriageId: string
  target?: DoorPreviewTarget
  bodyLayers: { id: string; assetId: string }[]
}>()
const emit = defineEmits<{ offsets: [value: DoorPreviewOffset[]] }>()
const bindings = ref<DoorBinding[]>([])
const selectedBinding = ref('')
const direction = ref<DoorDirection>('opening')
const side = ref<DoorSide | 'both'>('both')
const progress = ref(0)
const playing = ref(false)
let frame: number | undefined
const durationMs = 3200

function bindingKey(target: DoorPreviewTarget) {
  return JSON.stringify([target.layerId, target.assetId, ...[...target.partIds].sort()])
}

const doors = computed(() => bindings.value.filter(door =>
  props.bodyLayers.some(layer => layer.id === door.layerId && layer.assetId === door.assetId)))
const activeDoor = computed(() => doors.value.find(door => bindingKey(door) === selectedBinding.value) ?? doors.value[0])
const canBind = computed(() => {
  const target = props.target
  return !!target && !doors.value.some(door => bindingKey(door) === bindingKey(target))
})
const offsets = computed(() => {
  if (!props.active) return []
  return doors.value
    .filter(door => side.value === 'both' || side.value === door.side)
    .map(door => ({
      layerId: door.layerId,
      assetId: door.assetId,
      partIds: door.partIds,
      name: door.name,
      ...doorOffset(door.preset, direction.value, door.side, progress.value, door.outward, door.longitudinal),
    }))
})
watch(offsets, value => emit('offsets', value), { immediate: true })

function bindTarget() {
  if (!props.target || !canBind.value) return
  bindings.value.push({ ...props.target, side: 'left', preset: 'standard', outward: 0.06, longitudinal: 0.7 })
  selectedBinding.value = bindingKey(props.target)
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

function updateDistance(door: DoorBinding, field: 'outward' | 'longitudinal', event: Event) {
  const input = event.target as HTMLInputElement
  if (Number.isFinite(input.valueAsNumber)) {
    door[field] = field === 'outward' ? Math.max(0, input.valueAsNumber) : input.valueAsNumber
  }
  input.value = String(door[field])
}

watch(direction, stop)
watch(() => props.target, target => {
  if (!target) return
  const key = bindingKey(target)
  if (doors.value.some(door => bindingKey(door) === key)) selectedBinding.value = key
})
watch(() => props.active, active => { if (!active) stop() })
watch(() => props.carriageId, () => { stop(); progress.value = 0 })
onBeforeUnmount(stop)
</script>

<template>
  <section v-show="active" class="door-panel" :aria-label="t('doorPreview')">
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
    </div>
    <div class="door-settings">
      <header class="door-heading">
        <h2>{{ t('doorParts') }}</h2>
        <button type="button" :aria-label="t('bindDoorPart')" :title="t('bindDoorPart')" :disabled="!canBind" @click="bindTarget"><Plus :size="14" />{{ t('bindDoor') }}</button>
      </header>
      <p v-if="!doors.length">{{ t('doorBindingHint') }}</p>
      <section v-if="activeDoor" class="door-binding">
        <div class="door-picker">
          <select :value="bindingKey(activeDoor)" :aria-label="t('doorParts')" @change="selectedBinding = ($event.target as HTMLSelectElement).value">
            <option v-for="door in doors" :key="bindingKey(door)" :value="bindingKey(door)">{{ door.name }}</option>
          </select>
          <button type="button" :aria-label="t('removeDoorBinding')" :title="t('removeDoorBinding')" @click="bindings = bindings.filter(item => item !== activeDoor)"><Trash2 :size="14" /></button>
        </div>
        <label>{{ t('doorPreviewSide') }}<select v-model="activeDoor.side"><option value="left">{{ t('left') }}</option><option value="right">{{ t('right') }}</option></select></label>
        <label>{{ t('preset') }}<select v-model="activeDoor.preset"><option v-for="preset in doorPresets" :key="preset" :value="preset">{{ t(preset) }}</option></select></label>
        <label v-if="activeDoor.preset === 'plugFast' || activeDoor.preset === 'plugSlow'">{{ t('doorOutward') }}<input type="number" step="0.01" min="0" :value="activeDoor.outward" @change="updateDistance(activeDoor, 'outward', $event)" /></label>
        <label>{{ t('doorTravel') }}<input type="number" step="0.01" :value="activeDoor.longitudinal" @change="updateDistance(activeDoor, 'longitudinal', $event)" /></label>
      </section>
      <p>{{ t('doorPreviewOnly') }}</p>
    </div>
  </section>
</template>

<style scoped>
.door-panel{min-height:0;overflow:auto;color:var(--e-text);font-size:12px}
.door-playback{padding:12px 13px 14px;border-bottom:1px solid var(--e-border)}
.door-heading{display:flex;align-items:center;justify-content:space-between;gap:10px}
.door-heading h2{margin:0;color:var(--e-text);font-size:12px;font-weight:600}
.door-toolbar,.door-progress,.door-picker{display:grid;gap:8px;align-items:center}
.door-toolbar{grid-template-columns:repeat(2,minmax(0,1fr));margin-top:12px}
.door-toolbar label{display:grid;min-width:0;gap:5px;color:var(--e-muted)}
.door-progress{grid-template-columns:auto minmax(0,1fr) auto 60px;margin-top:10px;color:var(--e-muted);font-variant-numeric:tabular-nums}
.door-panel input,.door-panel select{box-sizing:border-box;width:100%;min-width:0;min-height:32px;padding:5px 7px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-bg);color:var(--e-text);font:inherit}
.door-panel button{display:inline-flex;align-items:center;justify-content:center;gap:6px;min-height:32px;padding:0 8px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-raised);color:var(--e-text);font:inherit}
.door-panel button:hover{background:var(--e-hover)}
.door-panel button:disabled{opacity:.45;cursor:default}
.door-progress input[type=range]{min-height:24px;padding:0;border:0;background:transparent;accent-color:#b6bfd3}
.door-panel button:focus-visible,.door-panel input:focus-visible,.door-panel select:focus-visible{outline:1px solid #b6bfd3;outline-offset:1px}
.door-settings{padding:12px 13px}
.door-settings p{margin:9px 0 0;color:var(--e-muted);line-height:1.5}
.door-binding{padding:10px 0 2px;border-bottom:1px solid var(--e-border)}
.door-picker{grid-template-columns:minmax(0,1fr) 32px;margin-bottom:12px}
.door-binding label{display:grid;grid-template-columns:minmax(78px,1fr) minmax(0,1.5fr);gap:8px;align-items:center;margin:0 0 8px;color:var(--e-muted)}
</style>
