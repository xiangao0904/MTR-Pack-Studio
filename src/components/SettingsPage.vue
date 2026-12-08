<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { ArrowLeft, Languages, MousePointer2 } from '@lucide/vue'
import { locale, localeOptions, setLocale, t } from '../i18n'

import { mouseControlMode, setMouseControlMode } from '../lib/mouse-control-settings'

const emit = defineEmits<{ back: [] }>()
const heading = ref<HTMLHeadingElement>()
onMounted(() => heading.value?.focus())
</script>

<template>
  <main class="settings-page" aria-labelledby="settings-heading">
    <div class="settings-content">
      <button type="button" class="settings-back" @click="emit('back')">
        <ArrowLeft :size="17" />
        {{ t('backToPreviousPage') }}
      </button>
      <h1 id="settings-heading" ref="heading" tabindex="-1">{{ t('settings') }}</h1>

      <div class="language-card">
        <div class="language-icon"><Languages :size="23" aria-hidden="true" /></div>
        <div class="language-content">
          <h2 id="language-heading">{{ t('language') }}</h2>
          <p id="language-hint">{{ t('languageHint') }}</p>
          <select class="language-select" :value="locale" aria-labelledby="language-heading" aria-describedby="language-hint" @change="setLocale(($event.target as HTMLSelectElement).value as typeof locale)">
            <option v-for="option in localeOptions" :key="option.value" :value="option.value" :lang="option.value">{{ t(option.label) }}</option>
          </select>
        </div>
      </div>
      <div class="language-card mouse-control-card">
        <div class="language-icon"><MousePointer2 :size="23" aria-hidden="true" /></div>
        <div class="language-content">
          <h2 id="mouse-control-heading">{{ t('mouseControlMode') }}</h2>
          <p id="mouse-control-hint">{{ t('mouseControlHint') }}</p>
          <div class="language-options" role="radiogroup" aria-labelledby="mouse-control-heading" aria-describedby="mouse-control-hint">
            <label class="language-option">
              <input type="radio" name="mouse-control-mode" value="direct" :checked="mouseControlMode === 'direct'" @change="setMouseControlMode('direct')" />
              <span>{{ t('mouseControlDirect') }}</span>
            </label>
            <label class="language-option">
              <input type="radio" name="mouse-control-mode" value="damping" :checked="mouseControlMode === 'damping'" @change="setMouseControlMode('damping')" />
              <span>{{ t('mouseControlDamping') }}</span>
            </label>
          </div>
        </div>
      </div>
    </div>
  </main>
</template>

<style scoped>
.settings-page {
  position: absolute;
  inset: 0;
  overflow: auto;
  background: #181c1f;
  color: #f4f5f7;
}
.settings-content {
  max-width: 860px;
  margin: 0 auto;
  padding: 36px clamp(24px, 5vw, 56px);
}
.settings-back {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 6px 9px;
  margin-left: -9px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #bdc6cf;
  font-size: 13px;
}
.settings-back:hover { background: #2d343c; color: #fff; }
h1 {
  margin: 14px 0 24px;
  font: 600 36px/1.2 Outfit, 'Segoe UI', sans-serif;
}
h1:focus { outline: none; }
.language-card {
  display: flex;
  align-items: flex-start;
  gap: 16px;
  padding: 22px;
  border: 1px solid #414a54;
  border-radius: 11px;
  background: #242a30;
}
.mouse-control-card { margin-top: 18px; }
.language-icon {
  display: grid;
  place-items: center;
  flex: none;
  width: 42px;
  height: 42px;
  border: 1px solid #4b5662;
  border-radius: 8px;
  background: #333c46;
  color: #e2e9f0;
}
.language-content { flex: 1; min-width: 0; }
h2 { margin: 0; font-size: 17px; font-weight: 600; }
p { margin: 5px 0 17px; color: #b8c1ca; font-size: 13px; }
.language-select {
  min-width: 200px;
  max-width: 100%;
  padding: 10px 12px;
  border: 1px solid #4b5662;
  border-radius: 7px;
  background: #1c2126;
  color: #d9e1e9;
  font: inherit;
  font-size: 14px;
  color-scheme: dark;
}
.language-options { display: flex; flex-wrap: wrap; gap: 10px; }
.language-option {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 132px;
  padding: 10px 12px;
  border: 1px solid #4b5662;
  border-radius: 7px;
  color: #d9e1e9;
  background: #1c2126;
  cursor: pointer;
  font-size: 14px;
}
.language-option:hover { border-color: #8493a2; }
.language-option:has(input:checked) {
  border-color: #9aaaae;
  background: #333d47;
  color: #fff;
}
.language-option input { margin: 0; accent-color: #cfdfed; }
</style>
