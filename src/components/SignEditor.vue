<script setup lang="ts">
import { nextTick, onMounted, ref, watch } from 'vue'
import { ArrowLeft, Signpost, Trash2, Upload } from '@lucide/vue'
import { t } from '../i18n'
import { chooseTextureImport, useAssetChoices } from '../lib/asset-workflow'
import { useEditorSession } from '../lib/editor-session'
import { deleteSign, getImageAsset, getSign, updateSign, type ContentEntry, type SignDefinition, type ValidationIssue } from '../lib/projects'

const props = defineProps<{ projectPath: string; entry: ContentEntry }>()
const emit = defineEmits<{
  back: []; export: []; changed: [entry: ContentEntry]; deleted: [entry: ContentEntry]
  status: [value: 'saving'|'saved'|'failed']; error: [message: string]; ready: []
}>()
const sign = ref<SignDefinition>()
const root = ref<HTMLElement>()
const image = ref('')
const removing = ref(false)
const importing = ref(false)
const { textures, load: loadAssets } = useAssetChoices(() => props.projectPath)
const session = useEditorSession(sign, {
  save: value => updateSign(props.projectPath, value, value.revision),
  changed: value => emit('changed', { ...props.entry, name: value.name, updatedAt: Date.now() }),
  status: status => emit('status', status),
  error: cause => emit('error', String(cause)),
  blocked: () => false,
  afterRestore: async () => {},
})

onMounted(async () => {
  try {
    session.reset(await getSign(props.projectPath, props.entry.id))
    await nextTick()
    emit('ready')
  } catch (cause) { session.report(cause); emit('ready') }
})
watch(() => sign.value?.textureHash, async (hash, _, cleanup) => {
  let active = true
  let url = ''
  image.value = ''
  cleanup(() => { active = false; if (url) URL.revokeObjectURL(url) })
  if (!hash) return
  try {
    const bytes = await getImageAsset(hash)
    if (active) image.value = url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
  } catch (cause) { if (active) session.report(cause) }
})

async function importTexture() {
  importing.value = true
  try {
    const hash = await chooseTextureImport()
    if (hash && sign.value) sign.value.textureHash = hash
    if (hash) await loadAssets('texture')
  } catch (cause) { session.report(cause) }
  finally { importing.value = false }
}
async function remove() {
  try {
    await session.flush()
    await deleteSign(props.projectPath, props.entry.id)
    emit('deleted', props.entry)
  } catch (cause) { session.report(cause) }
}
async function focusIssue(issue: ValidationIssue) {
  await nextTick()
  const fields = root.value?.querySelectorAll<HTMLElement>('[data-field]')
  Array.from(fields ?? []).find(field => field.dataset.field === issue.field)?.focus()
}
defineExpose({ flush: session.flush, focusIssue })
</script>

<template>
  <div ref="root" class="sign-editor">
    <header>
      <button type="button" @click="emit('back')"><ArrowLeft :size="16" />{{ t('backToSigns') }}</button>
      <h1>{{ sign?.name || entry.name }}</h1>
      <button type="button" @click="emit('export')">{{ t('exportPack') }}</button>
    </header>
    <div v-if="sign" class="sign-layout">
      <div class="sign-preview" :style="{ backgroundColor: sign.backgroundColor ? '#' + sign.backgroundColor : undefined, flexDirection: sign.flipCustomText ? 'row' : 'row-reverse' }">
        <img v-if="image" :src="image" :alt="sign.name" :class="{ small: sign.small }" :style="{ transform: sign.flipTexture ? 'scaleX(-1)' : undefined }" />
        <Signpost v-else :size="32" />
        <span v-if="sign.customText">{{ sign.customText.split('|').join(' / ') }}</span>
      </div>
      <section class="inspector-section">
        <label>{{ t('signName') }}<input v-model="sign.name" maxlength="80" /></label>
        <label>{{ t('exportId') }}<input v-model="sign.exportId" data-field="exportId" /></label>
        <label>{{ t('signText') }}<input v-model="sign.customText" /></label>
        <label>{{ t('signBackground') }}<input v-model.trim="sign.backgroundColor" maxlength="6" data-field="backgroundColor" placeholder="RRGGBB" /></label>
        <label class="switch-row">{{ t('signFlipText') }}<input v-model="sign.flipCustomText" type="checkbox" /></label>
        <label class="switch-row">{{ t('signFlipTexture') }}<input v-model="sign.flipTexture" type="checkbox" /></label>
        <label class="switch-row">{{ t('signSmall') }}<input v-model="sign.small" type="checkbox" /></label>
        <button type="button" data-field="textureHash" :disabled="importing" @click="importTexture"><Upload :size="15" />{{ t('chooseTexture') }}</button>
        <label>{{ t('chooseFromLibrary') }}
          <select v-model="sign.textureHash" @focus="loadAssets('texture')">
            <option :value="null">{{ t('signNoTexture') }}</option>
            <option v-if="sign.textureHash && !textures.some(texture => texture.hash === sign?.textureHash)" :value="sign.textureHash">{{ t('signCurrentTexture') }}</option>
            <option v-for="texture in textures" :key="texture.hash" :value="texture.hash">{{ texture.name }}</option>
          </select>
        </label>
        <button v-if="!removing" type="button" @click="removing = true"><Trash2 :size="15" />{{ t('delete') }}</button>
        <div v-else>
          <button type="button" @click="remove">{{ t('delete') }}</button>
          <button type="button" @click="removing = false">{{ t('cancel') }}</button>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.sign-editor { padding: 24px; overflow: auto; height: 100%; }
header { display: flex; align-items: center; gap: 16px; margin-bottom: 20px; }
header h1 { flex: 1; margin: 0; }
button { display: inline-flex; align-items: center; gap: 6px; }
.sign-layout { display: grid; grid-template-columns: minmax(220px, 1fr) minmax(240px, 360px); gap: 24px; align-items: start; }
.sign-preview { display: flex; align-items: center; justify-content: center; min-height: 180px; gap: 12px; padding: 24px; border: 1px solid currentColor; border-radius: 8px; overflow-wrap: anywhere; }
.sign-preview img { width: 64px; height: 64px; object-fit: contain; }
.sign-preview img.small { width: 48px; height: 48px; }
@media (max-width: 760px) { .sign-layout { grid-template-columns: 1fr; } }
</style>
