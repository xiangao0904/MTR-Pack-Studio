<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { ArrowLeft, Eye, EyeOff, Maximize, Undo2, Redo2, Upload } from '@lucide/vue'
import { t } from '../i18n'
import { toPreviewLayer } from '../lib/preview-layer'
import EditorWorkspace from './EditorWorkspace.vue'
import LoadingProgress from './LoadingProgress.vue'
const ModelViewport = defineAsyncComponent(() => import('./ModelViewport.vue'))
import ModelHierarchy from './ModelHierarchy.vue'
import { partSelectionIds, setModelVisibility, type VisibilityTarget } from '../lib/model-tree'
import MaterialEditor from './MaterialEditor.vue'
import ViewportModeControls from './ViewportModeControls.vue'
import { defaultViewportSettings, type PreviewRenderMode } from '../lib/viewport-settings'
import { useEditorSession, useModelSelection } from '../lib/editor-session'
import { attachEyeCandyModel, getEyeCandy, getModelAsset, importEyeCandyModel, updateEyeCandy, type AssetDefinition, type ContentEntry, type MaterialProperties, type ModelTransform, type EyeCandyDefinition, type TextureChannel, type ValidationIssue } from '../lib/projects'
import { chooseModelImport, chooseTextureImport, useAssetChoices } from '../lib/asset-workflow'
import { setMaterialTexture } from '../lib/model-material'

const props = defineProps<{ projectPath: string; entry: ContentEntry }>()
const emit = defineEmits<{ back: []; export: []; changed: [entry: ContentEntry]; status: [value: 'saving'|'saved'|'failed']; error: [message: string]; ready: [] }>()
const eyeCandy = ref<EyeCandyDefinition>()
const assets = ref<Record<string, AssetDefinition>>({})
const { selectedLayerId, selectedPartId, selectedInstanceKey, selectModel: select } = useModelSelection()
const query = ref('')
const busy = ref(false), loadError = ref('')
const viewport = ref<{fitView:()=>void}>()
const viewportReady=ref(false)
const root = ref<HTMLElement>()
const mode = ref<PreviewRenderMode>('material'), grid = ref(false), wireframe = ref(false)
const settings = ref({ studio: defaultViewportSettings('studio'), material: defaultViewportSettings('material'), minecraft: defaultViewportSettings('minecraft') })
const texturePicker = ref<{materialId:string;channel?:TextureChannel;layerId:string}>()
const { models, textures, load: loadAssetChoices } = useAssetChoices(() => props.projectPath)
const modelPicker = ref(false)
let alive = true
let operation: Promise<void> | undefined
const legacyModels = computed(() => (eyeCandy.value?.models.length || 0) > 1)
const selected = computed(() => eyeCandy.value?.models.find(layer => layer.id === selectedLayerId.value))
const asset = computed(() => selected.value ? assets.value[selected.value.assetId] : undefined)
const selectedPartIds = computed(() => partSelectionIds(asset.value?.parts, selectedPartId.value, asset.value?.sourceFormat))
const previewLayers = computed(() => {
  const document = eyeCandy.value
  if (!document) return []
  return document.models.map(layer =>
    toPreviewLayer(layer, { key: layer.id, carriageId: document.id }, assets.value[layer.assetId]),
  )
})
const identityTransform = (): ModelTransform => ({translation:[0,0,0],rotation:[0,0,0],scale:[1,1,1]})
const axes = ['axisX','axisY','axisZ'] as const
function transformValue(field: keyof ModelTransform, index: number) {
  const layer = selected.value
  const transforms = selectedPartId.value
    ? selectedPartIds.value.map(id => layer?.partTransforms?.[id])
    : [layer?.transform]
  const fallback = identityTransform()[field][index]!
  const values = new Set(transforms.map(transform => transform?.[field][index] ?? fallback))
  if (values.size > 1) return ''
  const value = values.values().next().value ?? fallback
  return field === 'rotation' ? Math.round(value * 180 / Math.PI * 10000) / 10000 : value
}
function changeTransform(field: keyof ModelTransform, index: number, event: Event) {
  const value = (event.target as HTMLInputElement).valueAsNumber
  if (!selected.value || !Number.isFinite(value) || (field === 'scale' && value <= 0)) return
  const layer = selected.value
  const coordinate = field === 'rotation' ? value * Math.PI / 180 : value
  if (selectedPartId.value) {
    const transforms = layer.partTransforms ||= {}
    for (const id of selectedPartIds.value) {
      const transform = transforms[id] ||= identityTransform()
      transform[field][index] = coordinate
    }
  } else {
    const transform = layer.transform ||= identityTransform()
    transform[field][index] = coordinate
  }
}
function resetTransform() {
  modify(() => {
    if (!selected.value) return
    if (selectedPartId.value) {
      for (const id of selectedPartIds.value) delete selected.value.partTransforms?.[id]
    } else selected.value.transform = identityTransform()
  })
}
const session = useEditorSession(eyeCandy, {
  save: snapshot => updateEyeCandy(props.projectPath, snapshot, snapshot.revision),
  changed: saved => emit('changed', { ...props.entry, name: saved.name, updatedAt: Date.now() }),
  status: status => emit('status', status),
  error: cause => emit('error', cause instanceof Error ? cause.message : String(cause)),
  blocked: () => busy.value,
  historyEnabled: () => !legacyModels.value,
  operation: () => operation,
  afterRestore: async () => {
    if (!selected.value) select(eyeCandy.value?.models[0]?.id ?? '')
    await loadAssets()
  },
})
const { canUndo, canRedo, saveFailed, flush, flushEdits, travelHistory } = session
async function load() {
  busy.value=true
  try {
    const loaded = await getEyeCandy(props.projectPath, props.entry.id)
    session.reset(loaded)
    await loadAssets(); selectedLayerId.value=loaded.models[0]?.id||''; loadError.value=''
    emit('error','');emit('status','saved'); busy.value=false; await nextTick(); emit('ready')
  } catch(cause) { loadError.value=String(cause); session.report(cause) } finally { busy.value=false }
}
async function loadAssets() { for (const layer of eyeCandy.value?.models||[]) if (!assets.value[layer.assetId]) assets.value[layer.assetId]=await getModelAsset(layer.assetId) }
function perform(action: () => Promise<void>) {
  if(busy.value)return
  busy.value=true
  operation=(async()=>{try{await flushEdits();await action()}catch(cause){session.report(cause);throw cause}finally{busy.value=false;operation=undefined}})()
  void operation.catch(()=>{})
}
function importModel() { perform(async()=>{
  if(!eyeCandy.value)return
  const source=await chooseModelImport(); if(!source)return
  emit('status','saving')
  const replacingLegacy=legacyModels.value
  const result=await importEyeCandyModel(eyeCandy.value.id,source.path,source.overrides,eyeCandy.value.revision)
  applyModelEdit(result, replacingLegacy)
}) }
function applyModelEdit(result: Awaited<ReturnType<typeof importEyeCandyModel>>, replacingLegacy: boolean) {
  if(!alive)return
  session.applyDocument(result.eyeCandy);assets.value[result.asset.id]=result.asset
  selectedLayerId.value=result.eyeCandy.models[0]?.id||'';selectedPartId.value=''
  if(replacingLegacy)session.resetHistory()
  else session.record()
  emit('changed',{...props.entry,name:result.eyeCandy.name,updatedAt:Date.now()});emit('status','saved')
}
function modify(action:()=>void) { perform(async()=>{action();await flushEdits()}) }
function visibility(targets: VisibilityTarget[], visible: boolean) {
  if (legacyModels.value) return
  modify(() => setModelVisibility(eyeCandy.value!.models, targets, visible))
}
function materialChanged(id: string, properties: MaterialProperties, commit = true) {
  if (selected.value) session.editMaterial(selected.value, id, properties, commit)
}
function importTexture(id:string,channel?:TextureChannel){perform(async()=>{const layer=selected.value;if(!layer)return;const hash=await chooseTextureImport();if(!hash)return;setMaterialTexture(layer,id,hash,channel);await flushEdits()})}
function pickTexture(id:string,channel?:TextureChannel){perform(async()=>{const layerId=selectedLayerId.value;if(await loadAssetChoices('texture'))texturePicker.value={materialId:id,channel,layerId}})}
function applyTexture(hash:string){modify(()=>{const request=texturePicker.value,layer=eyeCandy.value?.models.find(item=>item.id===request?.layerId);if(request&&layer)setMaterialTexture(layer,request.materialId,hash,request.channel);texturePicker.value=undefined})}
async function reloadSaved(){if(busy.value||!window.confirm(t('eyeCandyReloadHint')))return;busy.value=true;try{await session.waitForIdle().catch(()=>{});await load()}finally{busy.value=false}}
function chooseModel(){perform(async()=>{if(await loadAssetChoices('model'))modelPicker.value=true})}
function attachModel(id:string){perform(async()=>{
  if(!eyeCandy.value)return
  const replacingLegacy=legacyModels.value
  emit('status', 'saving')
  const result = await attachEyeCandyModel(props.projectPath, eyeCandy.value.id, id, eyeCandy.value.revision)
  if (!alive) return
  modelPicker.value = false
  applyModelEdit(result, replacingLegacy)
})}
async function back(){try{await flush();emit('back')}catch{/* Keep failed edits open. */}}
async function focusIssue(issue:ValidationIssue){if(issue.layerId)selectedLayerId.value=issue.layerId;await nextTick();root.value?.querySelector<HTMLInputElement>(`[data-field="${CSS.escape(issue.field||'')}"]`)?.focus()}
onMounted(()=>void load())
onBeforeUnmount(()=>{alive=false})
defineExpose({flush,focusIssue})
</script>

<template>
  <div ref="root" class="eyeCandy-editor">
    <div v-if="busy" class="eyeCandy-loading"><LoadingProgress :label="eyeCandy?t('loadingAssets'):t('loadingEyeCandy')" /></div>
    <div v-if="loadError" role="alert">{{ loadError }}<button @click="load">{{ t('retry') }}</button></div>
    <template v-if="eyeCandy">
      <p v-if="legacyModels" class="legacy-models" role="status">{{ t('eyeCandyLegacyModels') }}</p>
      <div v-if="saveFailed" class="save-error"><button @click="flush().catch(()=>{})">{{ t('retry') }}</button><button @click="reloadSaved">{{ t('reloadEyeCandy') }}</button></div>
      <EditorWorkspace>
        <template #toolbar>
          <header class="eyeCandy-toolbar"><button @click="back"><ArrowLeft :size="16"/>{{ t('decorativeObjects') }}</button><button @click="viewport?.fitView()"><Maximize :size="16"/>{{ t('fitView') }}</button><button :disabled="busy||!canUndo" :title="t('undo')" @click="travelHistory('undo')"><Undo2 :size="16"/></button><button :disabled="busy||!canRedo" :title="t('redo')" @click="travelHistory('redo')"><Redo2 :size="16"/></button><ViewportModeControls v-model:mode="mode" v-model:settings="settings[mode]" v-model:show-grid="grid" v-model:wireframe="wireframe"/><button class="export" @click="emit('export')"><Upload :size="16"/>{{ t('exportPack') }}</button></header>
        </template>
        <template #sidebar>
          <h2>{{ t('eyeCandyModel') }}</h2><button :disabled="busy" @click="importModel"><Upload :size="15"/>{{ t(selected ? 'replaceModel' : 'import') }}</button><button :disabled="busy" @click="chooseModel">{{ t('chooseFromLibrary') }}</button><div class="layer-list"><button v-for="layer in eyeCandy.models" :key="layer.id" :class="{active:selectedLayerId===layer.id}" @click="select(layer.id)"><component :is="layer.visible?Eye:EyeOff" :size="15"/><span>{{ layer.name }}</span></button></div>
        </template>
        <template #viewport>
          <ModelViewport ref="viewport" :assets="previewLayers" :guides="[]" :ground-height="0" :selected-layer="selectedLayerId" :selected-part-ids="selectedPartIds" :selected-instance-key="selectedInstanceKey || selectedLayerId" :render-mode="mode" :settings="settings[mode]" :show-grid="grid" :wireframe="wireframe" @select="select($event.layerId,$event.partId,$event.instanceKey)" @clear-selection="selectedPartId=''" @error="emit('error',$event)" @progress="viewportReady=false" @ready="viewportReady=true"/><div v-if="!viewportReady" class="eyeCandy-preview-loading"><LoadingProgress :label="t('loadingPreview')" /></div><p v-if="!eyeCandy.models.length" class="eyeCandy-empty">{{ t('eyeCandyEmpty') }}</p>
        </template>
        <template #tree>
          <input v-model="query" class="editor-workspace__tree-filter" :placeholder="t('searchParts')"/><ModelHierarchy :storage-key="`eyeCandy-tree:${eyeCandy.id}`" :name="eyeCandy.name" :root-label="t('eyeCandy')" :layers="eyeCandy.models" :assets="assets" :query="query" :selected-layer="selectedLayerId" :selected-part="selectedPartId" @select="select" @visibility="visibility"/>
        </template>
        <template #inspector>
          <fieldset :disabled="busy || legacyModels"><h2>{{ t('general') }}</h2><label>{{ t('eyeCandyName') }}<input v-model="eyeCandy.name" data-field="name" maxlength="80"/></label><label>{{ t('exportId') }}<input v-model="eyeCandy.exportId" data-field="exportId" pattern="[a-z0-9_.-]+"/></label><label>{{ t('description') }}<textarea v-model="eyeCandy.description" rows="3"/></label><label>{{ t('color') }}<input v-model="eyeCandy.color" data-field="color" pattern="[a-fA-F0-9]{6}" maxlength="6"/><small>{{ t('eyeCandyColorHint') }}</small></label>
          <template v-if="selected"><h2>{{ t('modelLayer') }}</h2><label>{{ t('fieldName') }}<input v-model="selected.name"/></label><label class="check"><input v-model="selected.visible" type="checkbox"/>{{ t('visible') }}</label><label class="check"><input v-model="selected.flipTextureV" type="checkbox"/>{{ t('flipV') }}</label><section class="transform-controls"><h2>{{ t('transform') }} · {{ selectedPartId ? t('selectedPart') : t('selectedLayer') }}</h2><p>{{ t('eyeCandyTransformHint') }}</p><div v-for="field in (['translation','rotation','scale'] as const)" :key="field"><span>{{ t(field === 'scale' ? 'scaleRatio' : field) }}</span><div class="transform-axes"><label v-for="(axis,index) in axes" :key="axis">{{ t(axis) }}<input :value="transformValue(field,index)" :data-field="field" type="number" :min="field === 'scale' ? 0.001 : undefined" :step="field === 'rotation' ? 1 : 0.01" @input="changeTransform(field,index,$event)"/></label></div></div><button @click="resetTransform">{{ t('resetTransform') }}</button></section><p v-for="warning in asset?.warnings" :key="warning" class="warning">{{ warning }}</p><MaterialEditor v-for="material in asset?.materials" :key="material.id" :material="material" :binding="selected.materialBindings.find(item=>item.materialId===material.id)" @change="(properties,commit) => materialChanged(material.id,properties,commit)" @texture="importTexture(material.id,$event)" @pick="pickTexture(material.id,$event)" @reset="selected.materialBindings=selected.materialBindings.filter(item=>item.materialId!==material.id)"/></template></fieldset>
        </template>
      </EditorWorkspace>
      <div v-if="modelPicker" class="eyeCandy-picker" @click.self="modelPicker=false"><section><h2>{{ t('chooseFromLibrary') }}</h2><button v-for="model in models" :key="model.id" @click="attachModel(model.id)">{{ model.name }}</button><p v-if="!models.length">{{ t('noLibraryModels') }}</p><button @click="modelPicker=false">{{ t('cancel') }}</button></section></div>
      <div v-if="texturePicker" class="eyeCandy-picker" @click.self="texturePicker=undefined"><section><h2>{{ t('chooseFromLibrary') }}</h2><button v-for="texture in textures" :key="texture.hash" @click="applyTexture(texture.hash)">{{ texture.name }}</button><p v-if="!textures.length">{{ t('noTexture') }}</p><button @click="texturePicker=undefined">{{ t('cancel') }}</button></section></div>
    </template>
  </div>
</template>

<style scoped>
.eyeCandy-editor{--e-border:var(--studio-border,#ffffff12);--e-text:var(--studio-text,#eef0f3);--e-muted:var(--studio-muted,#92969f);height:100%;min-height:480px;display:flex;flex-direction:column;color:var(--e-text);font:12px var(--studio-font,'Segoe UI',sans-serif);background:var(--studio-bg,#191b1f)}.eyeCandy-toolbar{min-height:48px;display:flex;align-items:center;gap:8px;padding:6px 12px;border-bottom:1px solid var(--e-border)}button{display:inline-flex;align-items:center;justify-content:center;gap:7px;padding:7px 9px;border:1px solid var(--e-border);border-radius:5px;background:#23252a;color:inherit;font:inherit;cursor:pointer}button:hover,button.active{background:#353840}button:disabled{opacity:.4;cursor:default}.eyeCandy-toolbar .export{margin-left:auto;background:#e4e5e8;color:#25272c}.eyeCandy-toolbar label{display:flex;align-items:center;gap:6px}.eyeCandy-toolbar input{width:55px}h2{font-size:12px;font-weight:600;margin:8px 0 12px}.layer-list{flex:1;display:flex;flex-direction:column;gap:5px}.layer-list button{justify-content:flex-start;text-align:left;overflow-wrap:anywhere}.eyeCandy-empty{position:absolute;bottom:18px;left:12px;right:12px;text-align:center;pointer-events:none;color:var(--e-muted)}input,textarea{box-sizing:border-box;width:100%;background:#16181c;border:1px solid var(--e-border);border-radius:4px;color:inherit;padding:7px;font:inherit}label{display:grid;gap:6px;margin-bottom:12px;color:var(--e-muted)}.check{display:flex;align-items:center}.check input{width:auto}fieldset{border:0;padding:0;min-width:0}p{color:var(--e-muted);line-height:1.6}.warning{color:#d6bd89}input:focus,textarea:focus,button:focus-visible{outline:1px solid #a5aab5}.eyeCandy-picker{position:fixed;inset:0;background:#0008;z-index:1000;display:grid;place-items:center}.eyeCandy-picker section{background:#23252a;padding:20px;display:grid;gap:8px;max-height:70vh;min-width:300px;overflow:auto}@media(max-width:1100px){.eyeCandy-toolbar label{font-size:10px}}
.eyeCandy-editor{position:relative}.eyeCandy-loading{position:absolute;z-index:9;inset:0;display:grid;place-items:center;background:#191b1feb}.eyeCandy-preview-loading{position:absolute;z-index:3;inset:0;display:grid;place-items:center;background:#191b1feb;pointer-events:none}
</style>

<style scoped>
.legacy-models{margin:0;padding:10px 14px;color:#d6bd89;background:#d6bd890d;border-bottom:1px solid var(--e-border)}
.transform-controls{border-top:1px solid var(--e-border);margin-top:16px;padding-top:8px}.transform-axes{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:6px;margin-top:6px}.transform-axes label{font-size:10px}.transform-axes input{min-width:0;padding:6px 3px}
</style>
