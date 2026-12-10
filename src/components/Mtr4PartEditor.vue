<script setup lang="ts">
import type { MessageKey } from '../i18n'
import { t } from '../i18n'
import { displayOptions, displayTypes, partConditions, partKinds, type Mtr4Part, type PartPosition } from '../lib/mtr4-vehicle'

const props = defineProps<{
  name: string; behavior?: Mtr4Part; mixedKind: boolean; mixedCondition: boolean; configured: boolean
  nativeModel: boolean; bodyModel: boolean
}>()
const emit = defineEmits<{ update: [patch: Mtr4Part]; reset: [] }>()
const kindLabels = ['partNormal', 'partDisplay', 'partFloor', 'partDoorway', 'partWeatherCover'] as const
const conditionLabels = ['partNormal', 'conditionDepot', 'conditionForwards', 'conditionBackwards',
  'conditionClosed', 'conditionOpened', 'conditionChristmasRed', 'conditionChristmasYellow',
  'conditionChristmasGreen', 'conditionChristmasBlue'] as const
const displayLabels = ['displayDestination', 'displayRoute', 'displayDeparture', 'displayNext',
  'displayNextKcr', 'displayNextMtr', 'displayNextUk', 'displayRouteColor', 'displayRouteRound'] as const
const displayOptionLabels = ['displaySingleLine', 'displayUpperCase', 'displaySpaceCjk', 'displayScroll',
  'displayScrollLrt', 'displaySevenSegment', 'displayAlignCjkLeft', 'displayAlignCjkRight', 'displayAlignLeft',
  'displayAlignRight', 'displayAlignTop', 'displayAlignBottom', 'displayCycleLanguages'] as const
const displayMeasurements = [
  ['displayXPadding', 'displayXPad', 0], ['displayYPadding', 'displayYPad', 0],
  ['displayMaxLineHeight', 'displayLineHeight', 1.5], ['displayCjkSizeRatio', 'displayCjkRatio', 1],
] as const
const positionFields = [
  ['positions', 'partPositions'], ['flippedPositions', 'partFlippedPositions'],
] as const
const timingFields = [
  ['openingFrom', 'doorOpeningFrom'], ['openingUntil', 'doorOpeningUntil'],
  ['closingFrom', 'doorClosingFrom'], ['closingUntil', 'doorClosingUntil'],
  ['flashOn', 'doorFlashOn'], ['flashOff', 'doorFlashOff'],
] as const satisfies readonly [keyof Mtr4Part, MessageKey][]

function canSetKind(kind: typeof partKinds[number]) {
  switch (kind) {
    case 'NORMAL': return true
    case 'DISPLAY': return props.nativeModel
    case 'DOORWAY':
    case 'FLOOR':
    case 'WEATHER_COVER': return props.bodyModel
  }
}

function changePositions(field: typeof positionFields[number][0], input: HTMLTextAreaElement) {
  const positions: PartPosition[] = []
  for (const line of input.value.split('\n').filter(line => line.trim())) {
    const values = line.split(',').map(value => value.trim())
    if (values.length !== 3 || values.some(value => !value || !Number.isFinite(Number(value)))) {
      input.setCustomValidity(t('partPositionInvalid'))
      input.reportValidity()
      return
    }
    positions.push(values.map(Number) as PartPosition)
  }
  input.setCustomValidity('')
  emit('update', { [field]: positions })
}
function changeTime(field: typeof timingFields[number][0], input: HTMLInputElement) {
  if (input.validity.valid) emit('update', { [field]: input.valueAsNumber || 0 })
  else input.value = String(props.behavior?.[field] ?? 0)
}
function toggleDisplayOption(option: typeof displayOptions[number], checked: boolean) {
  const chosen = new Set(props.behavior?.displayOptions)
  if (checked) chosen.add(option)
  else chosen.delete(option)
  emit('update', { displayOptions: displayOptions.filter(value => chosen.has(value)) })
}
</script>

<template>
  <section class="inspector-section">
    <h2>{{ t('mtr4Behavior') }}</h2>
    <p class="inspector-hint object-name" :title="name">{{ name }}</p>
    <label>{{ t('partKind') }}
      <select :value="mixedKind ? 'mixed' : (behavior?.kind ?? 'NORMAL')" @change="emit('update', { kind: ($event.target as HTMLSelectElement).value as Mtr4Part['kind'] })">
        <option v-if="mixedKind" value="mixed" disabled>{{ t('mixedPartSettings') }}</option>
        <option v-for="(kind, index) in partKinds" :key="kind" :value="kind" :disabled="!canSetKind(kind)">{{ t(kindLabels[index]!) }}</option>
      </select>
    </label>
    <p v-if="!nativeModel" class="inspector-hint">{{ t('displayNativeHint') }}</p>
    <p v-if="behavior?.kind === 'WEATHER_COVER' || (!nativeModel && (behavior?.kind === 'FLOOR' || behavior?.kind === 'DOORWAY'))" class="inspector-hint">{{ t('meshRegionPartHint') }}</p>
    <p v-if="behavior?.kind === 'DOORWAY' && !nativeModel" class="inspector-hint">{{ t('meshDoorwayHint') }}</p>
    <p v-if="behavior?.kind === 'FLOOR'" class="inspector-hint">{{ t('customFloorDoorwayHint') }}</p>
    <label>{{ t('partCondition') }}
      <select :value="mixedCondition ? 'mixed' : (behavior?.condition ?? 'NORMAL')" @change="emit('update', { condition: ($event.target as HTMLSelectElement).value as Mtr4Part['condition'] })">
        <option v-if="mixedCondition" value="mixed" disabled>{{ t('mixedPartSettings') }}</option>
        <option v-for="(condition, index) in partConditions" :key="condition" :value="condition">{{ t(conditionLabels[index]!) }}</option>
      </select>
    </label>
    <template v-if="!mixedKind && behavior?.kind === 'DISPLAY'">
      <label>{{ t('displayMode') }}
        <select :value="behavior.displayType ?? 'DESTINATION'" @change="emit('update', { displayType: ($event.target as HTMLSelectElement).value as Mtr4Part['displayType'] })">
          <option v-for="(mode, index) in displayTypes" :key="mode" :value="mode">{{ t(displayLabels[index]!) }}</option>
        </select>
      </label>
      <label>{{ t('displayDefault') }}<input :value="behavior.displayText ?? ''" @change="emit('update', { displayText: ($event.target as HTMLInputElement).value })" /></label>
      <div class="field-grid">
        <label>{{ t('displayLatinColor') }}<input type="color" :value="'#' + (behavior.displayColor ?? 'FFFFFF')" @change="emit('update', { displayColor: ($event.target as HTMLInputElement).value.slice(1) })" /></label>
        <label>{{ t('displayCjkColor') }}<input type="color" :value="'#' + (behavior.displayColorCjk ?? 'FFFFFF')" @change="emit('update', { displayColorCjk: ($event.target as HTMLInputElement).value.slice(1) })" /></label>
      </div>
      <div class="field-grid">
        <label v-for="[field, label, fallback] in displayMeasurements" :key="field">{{ t(label) }}
          <input type="number" step="any" min="0" :value="behavior[field] ?? fallback"
            @change="($event.target as HTMLInputElement).validity.valid && emit('update', { [field]: ($event.target as HTMLInputElement).valueAsNumber || 0 })" />
        </label>
        <label v-if="behavior.displayType === 'DEPARTURE_INDEX'">{{ t('displayZeroPad') }}
          <input type="number" step="1" min="0" max="2147483647" :value="behavior.displayPadZeros ?? 0"
            @change="($event.target as HTMLInputElement).validity.valid && emit('update', { displayPadZeros: ($event.target as HTMLInputElement).valueAsNumber || 0 })" />
        </label>
      </div>
      <details>
        <summary>{{ t('displayFormatting') }}</summary>
        <label v-for="(option, index) in displayOptions" :key="option" class="switch-row">
          <span>{{ t(displayOptionLabels[index]!) }}</span>
          <input type="checkbox" :checked="behavior.displayOptions?.includes(option)" @change="toggleDisplayOption(option, ($event.target as HTMLInputElement).checked)" />
        </label>
      </details>
    </template>
    <p class="inspector-hint">{{ t('partPositionsHint') }}</p>
    <label v-for="[field, label] in positionFields" :key="field">{{ t(label) }}
      <textarea rows="2" :value="behavior?.[field]?.map(point => point.join(', ')).join('\n') ?? ''"
        @input="($event.target as HTMLTextAreaElement).setCustomValidity('')" @change="changePositions(field, $event.target as HTMLTextAreaElement)" />
    </label>
    <details>
      <summary>{{ t('doorTiming') }}</summary>
      <div class="field-grid">
        <label v-for="[field, label] in timingFields" :key="field">{{ t(label) }}
          <input type="number" min="0" max="2147483647" step="1" :value="behavior?.[field] ?? 0" @change="changeTime(field, $event.target as HTMLInputElement)" />
        </label>
      </div>
    </details>
    <button v-if="configured" type="button" class="inspector-action" @click="emit('reset')">{{ t('resetPartBehavior') }}</button>
  </section>
</template>
