<script setup lang="ts">
import { t, type MessageKey } from '../i18n'
import type { InterCarModel } from '../lib/mtr4-vehicle'
import type { TextureCatalogItem } from '../lib/projects'

defineProps<{ model?: InterCarModel; label: MessageKey; textures: TextureCatalogItem[] }>()
const emit = defineEmits<{ toggle: []; load: []; import: [index: number]; texture: [index: number, hash: string | null]; dimension: [key: 'width'|'height'|'yOffset'|'zOffset', value: number] }>()
const dimensions = [['width', 'interCarWidth'], ['height', 'interCarHeight'],
  ['yOffset', 'interCarY'], ['zOffset', 'interCarZ']] as const
const faces = ['interCarInnerSide', 'interCarInnerTop', 'interCarInnerBottom',
  'interCarOuterSide', 'interCarOuterTop', 'interCarOuterBottom'] as const
</script>

<template>
  <section class="inspector-section">
    <label class="switch-row"><span>{{ t(label) }}</span><input type="checkbox" :checked="!!model" @change="emit('toggle')" /></label>
    <template v-if="model">
      <p class="inspector-hint">{{ t('interCarEnableEnds') }}</p>
      <div class="field-grid">
        <label v-for="[field, name] in dimensions" :key="field">{{ t(name) }}
          <input type="number" step="any" :min="field === 'yOffset' ? undefined : 0" :value="model[field]"
            @change="($event.target as HTMLInputElement).validity.valid && Number.isFinite(($event.target as HTMLInputElement).valueAsNumber) && emit('dimension', field, ($event.target as HTMLInputElement).valueAsNumber)" />
        </label>
      </div>
      <div v-for="(face, index) in faces" :key="face">
        <label>{{ t(face) }}
          <select :value="model.textures[index] ?? ''" @focus="emit('load')" @change="emit('texture', index, ($event.target as HTMLSelectElement).value || null)">
            <option value="">{{ t('signNoTexture') }}</option>
            <option v-if="model.textures[index] && !textures.some(texture => texture.hash === model?.textures[index])" :value="model.textures[index]">{{ t('signCurrentTexture') }}</option>
            <option v-for="texture in textures" :key="texture.hash" :value="texture.hash">{{ texture.name }}</option>
          </select>
        </label>
        <div class="inspector-actions">
          <button type="button" class="inspector-action" @click="emit('import', index)">{{ t('chooseTexture') }}</button>
        </div>
      </div>
    </template>
  </section>
</template>
