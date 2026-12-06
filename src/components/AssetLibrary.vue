<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref, type Directive } from 'vue'
import { Box, Image as ImageIcon, Plus, Search, Trash2, Upload } from '@lucide/vue'
import ModelViewport, { type PreviewLayer } from './ModelViewport.vue'
import LoadingProgress from './LoadingProgress.vue'
import { t } from '../i18n'
import { analyzeModelImport, chooseModelDependency, chooseModelFile, chooseTextureFile, deleteAsset, getImageAsset, getModelAsset, getTextureThumbnail, importModelAsset, importTextureFile, listAssets, renameAsset, storeAssetThumbnail, type AssetCatalog, type AssetDefinition } from '../lib/projects'

const props=defineProps<{projectPath:string}>()
const emit=defineEmits<{error:[message:string]}>()
const catalog=ref<AssetCatalog>({models:[],textures:[]})
const tab=ref<'model'|'texture'>('model')
const query=ref('')
const selectedId=ref('')
const selectedModel=ref<AssetDefinition>()
type AssetKind = 'model' | 'texture'
interface PreviewCard { kind: AssetKind; id: string }
const PREVIEW_CACHE_LIMIT = 96
const MAX_IMAGE_REQUESTS = 2
const grid = ref<HTMLElement>()
const thumbnails = ref(new Map<string, string>())
const textureDetail = ref('')
const activeThumbnail=ref('')
const cards = new Map<Element, PreviewCard>()
const nearby = new Map<string, PreviewCard>()
const loadingPreviews = new Set<string>()
const failedPreviews = new Set<string>()
let observer: IntersectionObserver | undefined
let selectionRequest = 0
let activeTextureRead: Promise<ArrayBuffer> | undefined
let alive=true
const busy=ref(false)
const loadingCatalog=ref(true)
const loadingSelection=ref(false)
const editingName=ref('')
const visibleModels=computed(()=>catalog.value.models.filter(item=>item.name.toLowerCase().includes(query.value.toLowerCase())))
const visibleTextures=computed(()=>catalog.value.textures.filter(item=>item.name.toLowerCase().includes(query.value.toLowerCase())))
const modelsById = computed(() => new Map(catalog.value.models.map(item => [item.id, item])))
const texturesById = computed(() => new Map(catalog.value.textures.map(item => [item.hash, item])))
const selectedModelItem=computed(()=>modelsById.value.get(selectedId.value))
const selectedTextureItem=computed(()=>texturesById.value.get(selectedId.value))
const thumbnailLayers=computed<PreviewLayer[]>(()=>activeThumbnail.value?[{key:activeThumbnail.value,assetId:activeThumbnail.value,layerId:activeThumbnail.value,carriageId:activeThumbnail.value,visible:true,z:0,reversed:false,bogieOffset:0,flipV:false,hiddenParts:[],bindings:[]}]:[])
const previewLayers=computed<PreviewLayer[]>(()=>selectedModel.value?[{key:selectedModel.value.id,assetId:selectedModel.value.id,layerId:selectedModel.value.id,carriageId:'asset',visible:true,z:0,reversed:false,bogieOffset:0,flipV:false,hiddenParts:[],bindings:[]}]:[])
function error(cause:unknown){emit('error',cause instanceof Error?cause.message:String(cause))}
const previewKey = (kind: AssetKind, id: string) => `${kind}:${id}`

const vPreview: Directive<HTMLElement, PreviewCard> = {
  mounted(element, binding) {
    cards.set(element, binding.value)
    observer?.observe(element)
  },
  beforeUnmount(element, binding) {
    observer?.unobserve(element)
    cards.delete(element)
    nearby.delete(previewKey(binding.value.kind, binding.value.id))
  },
}

function discardThumbnail(key: string) {
  const url = thumbnails.value.get(key)
  if (url) URL.revokeObjectURL(url)
  thumbnails.value.delete(key)
}

function trimThumbnails() {
  for (const key of thumbnails.value.keys()) {
    if (thumbnails.value.size <= PREVIEW_CACHE_LIMIT) break
    if (!nearby.has(key)) discardThumbnail(key)
  }
}

function saveThumbnail(key: string, image: Blob) {
  discardThumbnail(key)
  thumbnails.value.set(key, URL.createObjectURL(image))
  trimThumbnails()
}

function fillPreviewSlots() {
  if (!alive) return
  for (const [key, card] of nearby) {
    if (card.kind !== tab.value || thumbnails.value.has(key) || failedPreviews.has(key) || loadingPreviews.has(key)) continue
    const model = card.kind === 'model' ? modelsById.value.get(card.id) : undefined
    const texture = card.kind === 'texture' ? texturesById.value.get(card.id) : undefined
    if (model && !model.thumbnailHash) {
      if (!activeThumbnail.value) activeThumbnail.value = model.id
    } else if (loadingPreviews.size < MAX_IMAGE_REQUESTS) {
      if (model?.thumbnailHash) {
        void loadCardImage(card, getImageAsset(model.thumbnailHash).then(bytes => new Blob([bytes], { type: 'image/png' })))
      } else if (texture) {
        void loadCardImage(card, getTextureThumbnail(texture.hash, texture.width, texture.height))
      }
    }
  }
}

async function loadCardImage(card: PreviewCard, result: Promise<Blob>) {
  const key = previewKey(card.kind, card.id)
  loadingPreviews.add(key)
  try {
    const image = await result
    if (alive && (card.kind === 'model' ? modelsById.value : texturesById.value).has(card.id)) saveThumbnail(key, image)
  } catch (cause) {
    failedPreviews.add(key)
    if (alive && nearby.has(key)) error(cause)
  } finally {
    loadingPreviews.delete(key)
    fillPreviewSlots()
  }
}

async function onThumbnail(id:string,_signature:string,bytes:Uint8Array){
  if (!alive || activeThumbnail.value !== id) return
  saveThumbnail(previewKey('model', id), new Blob([bytes.slice().buffer], { type: 'image/png' }))
  try {
    const hash = await storeAssetThumbnail(id, bytes)
    const item = modelsById.value.get(id)
    if (item) item.thumbnailHash = hash
  } catch (cause) {
    if (alive) error(cause)
  } finally {
    if (activeThumbnail.value === id) activeThumbnail.value = ''
    fillPreviewSlots()
  }
}
function onThumbnailError(message: string) {
  const id = activeThumbnail.value
  if (!id) return
  failedPreviews.add(previewKey('model', id))
  error(message)
  activeThumbnail.value = ''
  fillPreviewSlots()
}
async function refresh(){
  loadingCatalog.value=true
  let result:AssetCatalog
  try{result=await listAssets(props.projectPath)}finally{loadingCatalog.value=false}
  if(!alive)return
  catalog.value=result
  const catalogKeys = new Set([
    ...result.models.map(item => previewKey('model', item.id)),
    ...result.textures.map(item => previewKey('texture', item.hash)),
  ])
  for (const key of thumbnails.value.keys()) if (!catalogKeys.has(key)) discardThumbnail(key)
  if (activeThumbnail.value && !modelsById.value.has(activeThumbnail.value)) activeThumbnail.value = ''
  failedPreviews.clear()
  fillPreviewSlots()
}
onMounted(() => {
  observer = new IntersectionObserver(entries => {
    for (const entry of entries) {
      const card = cards.get(entry.target)
      if (!card) continue
      const key = previewKey(card.kind, card.id)
      if (entry.isIntersecting) {
        nearby.set(key, card)
        const cached = thumbnails.value.get(key)
        if (cached) {
          thumbnails.value.delete(key)
          thumbnails.value.set(key, cached)
        }
      } else nearby.delete(key)
    }
    trimThumbnails()
    fillPreviewSlots()
  }, { root: grid.value, rootMargin: '200px 0px' })
  for (const element of cards.keys()) observer.observe(element)
  void refresh().catch(error)
})
onBeforeUnmount(() => {
  alive = false
  observer?.disconnect()
  for (const url of thumbnails.value.values()) URL.revokeObjectURL(url)
  clearSelection()
})

function clearSelection() {
  selectionRequest++
  selectedId.value = ''
  selectedModel.value = undefined
  editingName.value = ''
  loadingSelection.value = false
  if (textureDetail.value) URL.revokeObjectURL(textureDetail.value)
  textureDetail.value = ''
}

function changeTab(kind: AssetKind) {
  if (tab.value === kind) return
  clearSelection()
  tab.value = kind
}

async function select(kind: AssetKind, id: string) {
  if (selectedId.value === id && (loadingSelection.value || selectedModel.value || textureDetail.value)) return
  clearSelection()
  selectedId.value = id
  const request = selectionRequest
  loadingSelection.value = true
  try {
    if (kind === 'model') {
      const model = await getModelAsset(id)
      if (selectionRequest !== request) return
      selectedModel.value = model
      editingName.value = model.name
    } else {
      editingName.value = texturesById.value.get(id)?.name || ''
      if (activeTextureRead) await activeTextureRead.catch(() => {})
      if (selectionRequest !== request) return
      activeTextureRead = getImageAsset(id)
      try {
        const bytes = await activeTextureRead
        if (selectionRequest === request) textureDetail.value = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
      } finally { activeTextureRead = undefined }
    }
  } catch (cause) {
    if (selectionRequest === request) error(cause)
  } finally {
    if (selectionRequest === request) loadingSelection.value = false
  }
}
async function upload(){
  if(busy.value)return
  try{
    busy.value=true
    if(tab.value==='model'){
      const path=await chooseModelFile();if(!path)return
      const overrides:Record<string,string>={};let analysis=await analyzeModelImport(path,overrides)
      while(analysis.missingDependencies.length){for(const missing of analysis.missingDependencies){const name=missing.split(/[\\/]/).pop()||missing;const located=await chooseModelDependency(name);if(!located)return;overrides[name]=located}analysis=await analyzeModelImport(path,overrides)}
      const asset=await importModelAsset(path,overrides);await refresh();await select('model',asset.id)
    }else{
      const path=await chooseTextureFile();if(!path)return
      const hash=await importTextureFile(path);await refresh();await select('texture',hash)
    }
  }catch(cause){error(cause)}finally{busy.value=false}
}
async function saveName(){
  const name=editingName.value.trim();if(!selectedId.value||!name)return
  try{await renameAsset(tab.value,selectedId.value,name);await refresh();if(selectedModel.value)selectedModel.value.name=name}catch(cause){error(cause)}
}
async function remove(){
  if(!selectedId.value)return
  try{await deleteAsset(tab.value,selectedId.value);clearSelection();await refresh()}
  catch(cause){error(cause)}
}
</script>

<template>
  <div class="asset-library">
    <div v-if="loadingCatalog || busy" class="library-progress"><LoadingProgress :label="busy?t('importingAssets'):t('loadingAssets')" /></div>
    <div class="library-tools"><div class="library-tabs"><button :class="{active:tab==='model'}" @click="changeTab('model')">{{ t('assetModels') }} <span>{{ catalog.models.length }}</span></button><button :class="{active:tab==='texture'}" @click="changeTab('texture')">{{ t('assetTextures') }} <span>{{ catalog.textures.length }}</span></button></div><label class="library-search"><Search :size="16" /><input v-model="query" :placeholder="t('searchAssets')" /></label><button class="library-upload" :disabled="busy" @click="upload"><Upload :size="15" />{{ tab==='model'?t('importModelAsset'):t('importTextureAsset') }}</button></div>
    <div class="library-body"><div ref="grid" class="asset-grid">
      <template v-if="tab==='model'"><button v-for="item in visibleModels" :key="item.id" v-preview="{ kind: 'model', id: item.id }" :class="['asset-card',{active:selectedId===item.id}]" @click="select('model',item.id)"><span class="asset-icon"><img v-if="thumbnails.has(previewKey('model', item.id))" :src="thumbnails.get(previewKey('model', item.id))" alt="" /><Box v-else :size="30" /></span><strong>{{ item.name }}</strong><small>{{ item.sourceFormat.toUpperCase() }} · {{ item.partCount }} {{ t('parts') }} · {{ item.triangleCount.toLocaleString() }} {{ t('triangles') }}</small><small>{{ item.references.length }} {{ t('assetUses') }}</small></button></template>
      <template v-else><button v-for="item in visibleTextures" :key="item.hash" v-preview="{ kind: 'texture', id: item.hash }" :class="['asset-card',{active:selectedId===item.hash}]" @click="select('texture',item.hash)"><span class="asset-icon"><img v-if="thumbnails.has(previewKey('texture', item.hash))" :src="thumbnails.get(previewKey('texture', item.hash))" alt="" /><ImageIcon v-else :size="30" /></span><strong>{{ item.name }}</strong><small>{{ item.width }} × {{ item.height }}</small><small>{{ item.references.length }} {{ t('assetUses') }}</small></button></template>
      <div v-if="!(tab==='model'?visibleModels.length:visibleTextures.length)" class="asset-empty"><Plus :size="26" /><p>{{ t('assetEmpty') }}</p></div>
    </div><aside v-if="selectedModelItem||selectedTextureItem" class="asset-detail"><LoadingProgress v-if="loadingSelection" :label="t('loadingAssets')" /><div v-if="selectedModelItem" class="asset-preview"><ModelViewport :assets="previewLayers" :guides="[]" @error="error" /></div><img v-if="selectedTextureItem && textureDetail" class="texture-preview" :src="textureDetail" alt="" /><label>{{ t('fieldName') }}<input v-model="editingName" maxlength="80" @change="saveName" /></label><p v-if="selectedModelItem">{{ selectedModelItem.partCount }} {{ t('parts') }} · {{ selectedModelItem.triangleCount.toLocaleString() }} {{ t('triangles') }}</p><p v-if="selectedTextureItem">{{ selectedTextureItem.width }} × {{ selectedTextureItem.height }}</p><h3>{{ t('assetUsedBy') }}</h3><ul v-if="(selectedModelItem||selectedTextureItem)?.references.length"><li v-for="reference in (selectedModelItem||selectedTextureItem)?.references" :key="reference">{{ reference }}</li></ul><p v-else>{{ t('assetUnused') }}</p><button class="asset-delete" :disabled="!!(selectedModelItem||selectedTextureItem)?.references.length" @click="remove"><Trash2 :size="15" />{{ t('delete') }}</button></aside></div>
    <div v-if="activeThumbnail" class="thumbnail-renderer" aria-hidden="true"><ModelViewport :assets="thumbnailLayers" :guides="[]" :show-grid="false" :thumbnail-carriage-id="activeThumbnail" :thumbnail-model-signature="activeThumbnail" @thumbnail="onThumbnail" @error="onThumbnailError" /></div>
  </div>
</template>

<style scoped>
.asset-library{position:relative;display:flex;flex-direction:column;min-height:400px;height:calc(100% - 95px);border:1px solid #414850;border-radius:8px;overflow:hidden;background:#20252a;color:#e8edf2}.library-tools{display:flex;align-items:center;gap:14px;padding:14px;border-bottom:1px solid #3b4249}.library-tabs{display:flex;gap:5px}.library-tabs button,.library-upload,.asset-delete{border:1px solid #4b545d;border-radius:5px;background:#2a3036;color:inherit;padding:8px 11px;font:inherit;cursor:pointer}.library-tabs button.active{background:#e6edf5;color:#1a2026}.library-tabs span{opacity:.65;margin-left:4px}.library-search{display:flex;align-items:center;gap:8px;margin-left:auto;padding:7px 9px;border:1px solid #4b545d;border-radius:5px;color:#abb5c0}.library-search input{border:0;outline:0;background:none;color:inherit;width:150px}.library-upload,.asset-delete{display:flex;align-items:center;gap:7px}.library-upload:disabled,.asset-delete:disabled{opacity:.45;cursor:default}.library-body{display:flex;min-height:0;flex:1}.asset-grid{flex:1;min-width:0;overflow:auto;padding:18px;display:grid;grid-template-columns:repeat(auto-fill,minmax(190px,1fr));align-content:start;gap:14px}.asset-card{display:flex;flex-direction:column;gap:6px;text-align:left;min-width:0;padding:10px;border:1px solid #434b53;border-radius:7px;background:#282e34;color:inherit;cursor:pointer}.asset-card:hover,.asset-card.active{border-color:#c6d4e2}.asset-card strong,.asset-card small{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.asset-card small{color:#aab4be;font-size:11px}.asset-icon{height:130px;display:grid;place-items:center;overflow:hidden;background:#1c2125;color:#a9bacb;border-radius:4px}.asset-icon img{display:block;width:100%;height:100%;object-fit:contain}.asset-empty{grid-column:1/-1;display:grid;justify-items:center;padding:55px;color:#aab4be}.asset-detail{width:310px;flex:none;border-left:1px solid #3b4249;overflow:auto;padding:16px}.asset-preview{height:190px;margin-bottom:16px}.texture-preview{display:block;max-width:100%;max-height:190px;object-fit:contain;margin:0 auto 16px}.asset-detail label{display:grid;gap:6px;font-size:12px}.asset-detail input{padding:8px;border:1px solid #4b545d;border-radius:4px;background:#171b1f;color:inherit}.asset-detail p,.asset-detail li{color:#aeb8c1;font-size:12px;overflow-wrap:anywhere}.asset-detail h3{font-size:13px;margin-top:24px}.asset-detail ul{padding-left:18px}.asset-delete{margin-top:20px}.thumbnail-renderer{position:absolute;left:-10000px;top:0;width:240px;height:220px;pointer-events:none}@media(max-width:900px){.library-tools{flex-wrap:wrap}.library-search{margin-left:0}.asset-detail{width:240px}}
.library-progress{position:absolute;z-index:10;inset:0;display:grid;place-items:center;background:#20252ad9}
</style>
