<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { ArrowLeft } from '@lucide/vue'
import { locale, localeOptions, setLocale, t } from '../i18n'

import { mouseControlMode, setMouseControlMode, type MouseControlMode } from '../lib/mouse-control-settings'
import { autoCameraMotionBlur, setAutoCameraMotionBlur } from '../lib/camera-motion-settings'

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

      <div class="settings-list">
        <div class="settings-row">
          <div class="setting-description">
            <h2 id="language-heading">{{ t('language') }}</h2>
            <p id="language-hint">{{ t('languageHint') }}</p>
          </div>
            <select class="setting-select" :value="locale" aria-labelledby="language-heading" aria-describedby="language-hint" @change="setLocale(($event.target as HTMLSelectElement).value as typeof locale)">
              <option v-for="option in localeOptions" :key="option.value" :value="option.value" :lang="option.value">{{ t(option.label) }}</option>
            </select>
        </div>
        <div class="settings-row">
          <div class="setting-description">
            <h2 id="mouse-control-heading">{{ t('mouseControlMode') }}</h2>
            <p id="mouse-control-hint">{{ t('mouseControlHint') }}</p>
          </div>
          <select class="setting-select" :value="mouseControlMode" aria-labelledby="mouse-control-heading" aria-describedby="mouse-control-hint" @change="setMouseControlMode(($event.target as HTMLSelectElement).value as MouseControlMode)">
            <option value="direct">{{ t('mouseControlDirect') }}</option>
            <option value="damping">{{ t('mouseControlDamping') }}</option>
          </select>
        </div>
        <div class="settings-row">
          <div class="setting-description">
            <h2 id="camera-motion-blur-heading">{{ t('cameraMotionBlur') }}</h2>
            <p id="camera-motion-blur-hint">{{ t('cameraMotionBlurHint') }}</p>
          </div>
          <input id="camera-motion-blur" type="checkbox" class="setting-checkbox"
            :checked="autoCameraMotionBlur"
            aria-labelledby="camera-motion-blur-heading" aria-describedby="camera-motion-blur-hint"
            @change="setAutoCameraMotionBlur(($event.target as HTMLInputElement).checked)" />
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
  max-width: 800px;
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
  font: 600 28px/1.2 Outfit, 'Segoe UI', sans-serif;
}
h1:focus { outline: none; }
.settings-list { border-top: 1px solid #343c44; }
.settings-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 200px;
  align-items: center;
  gap: 32px;
  padding: 20px 0;
  border-bottom: 1px solid #343c44;
}
.setting-description { min-width: 0; }
h2 { margin: 0; font-size: 14px; font-weight: 500; }
p { margin: 5px 0 0; color: #98a3ae; font-size: 12px; line-height: 1.5; }
.setting-select {
  width: 100%;
  min-width: 0;
  padding: 7px 10px;
  border: 1px solid #46515c;
  border-radius: 5px;
  background: #242a30;
  color: #e0e6ec;
  font: inherit;
  font-size: 13px;
  color-scheme: dark;
}
.setting-select:hover { border-color: #738291; }
.setting-select:focus-visible { outline: 2px solid #9abbd8; outline-offset: 2px; }
.setting-checkbox {
  justify-self: end;
  width: 18px;
  height: 18px;
  margin: 0;
  accent-color: #9dbce1;
  cursor: pointer;
}
.setting-checkbox:focus-visible { outline: 2px solid #9abbd8; outline-offset: 3px; }
@media (max-width: 560px) {
  .settings-row { grid-template-columns: 1fr; gap: 12px; }
  .setting-select { max-width: 240px; }
}
</style>
