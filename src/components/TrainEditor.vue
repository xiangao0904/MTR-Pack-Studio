<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { AlertTriangle, ArrowDown, ArrowLeft, ArrowUp, Box, BoxSelect, ChevronRight, Copy, Eye, EyeOff, FileBox, Grid3X3, Maximize, Plus, RotateCw, Search, Trash2, Upload, Undo2, Redo2, TrainTrack } from '@lucide/vue'
import type { PreviewLayer } from './ModelViewport.vue'
import LoadingProgress from './LoadingProgress.vue'
const ModelViewport = defineAsyncComponent(() => import('./ModelViewport.vue'))
import MaterialEditor from './MaterialEditor.vue'
import type { MaterialProperties, ModelTransform, RenderStage, TextureChannel } from '../lib/projects'
import ModelHierarchy from './ModelHierarchy.vue'
import { partSelectionIds } from '../lib/model-tree'
import ViewportModeControls from './ViewportModeControls.vue'
import SceneSettingsPanel from './SceneSettingsPanel.vue'
import DoorPreviewPanel from './DoorPreviewPanel.vue'
import type { DoorPreviewOffset, DoorPreviewTarget } from '../lib/door-preview'
import { loadViewportPreferences, type PreviewRenderMode } from '../lib/viewport-settings'
import { EditorHistory, trainHistorySnapshot } from '../lib/editor-history'
import { t } from '../i18n'
import { getProject, getRail, type RailDefinition, analyzeModelImport, attachModelAsset, chooseModelDependency, chooseModelFile, chooseTextureFile, deleteAsset, importTextureFile, listAssets, listModelAssets, storeImageBytes, getImageAsset, getModelAsset, getTrain, importModel, updateTrain, type AssetCatalog, type AssetDefinition, type CarPlacementRule, type CarriageDefinition, type ContentEntry, type ModelLayer, type TrainDefinition, type ValidationIssue } from '../lib/projects'
import { arrangeConsist, matchesPlacement } from '../lib/train-preview'
import { SaveQueue } from '../lib/save-queue'
import { carriageThumbnailSignature } from '../lib/thumbnail-signature'
import { isBuiltInRailId } from '../lib/rail-preview-options'

const props = defineProps<{ projectPath: string; entry: ContentEntry }>()
const emit = defineEmits<{ back: []; export: []; changed: [entry: ContentEntry]; status: [value: 'saving' | 'saved' | 'failed']; error: [message: string]; ready: [] }>()
type Tab = 'general' | 'models' | 'placement' | 'mtr3'
const editorMode = ref<'model' | 'animation'>('model')
const doorOffsets = ref<DoorPreviewOffset[]>([])
const train = ref<TrainDefinition>()
const selectedCarriageId = ref('')
const selectedLayerId = ref('')
const selectedPartId = ref('')
const selectedInstanceKey = ref('')
const picker = ref<{kind:'model';slot:'body'|'bogie1'|'bogie2';replace?:ModelLayer}|{kind:'texture';materialId:string;channel?:TextureChannel}>()
const catalog = ref<AssetCatalog>({models:[],textures:[]})
const catalogLoading = ref(false)
let catalogRequest = 0
const assetQuery = ref('')
const pickerItems = computed(() => (picker.value?.kind==='model' ? catalog.value.models : catalog.value.textures).filter(item=>item.name.toLowerCase().includes(assetQuery.value.toLowerCase())))
const vehicleLightsOn = ref(true)
const projectRails = ref<RailDefinition[]>([])
const railModelId = ref(localStorage.getItem(`mtr-pack-studio:rail-preview:${props.projectPath}`) || '')
const previewRail = computed(() => projectRails.value.find(rail => rail.id === railModelId.value))
watch(railModelId, value => localStorage.setItem(`mtr-pack-studio:rail-preview:${props.projectPath}`, value))
async function loadProjectRails() {
  const project = await getProject(props.projectPath)
  projectRails.value = await Promise.all(project.content.filter(entry => entry.kind === 'rail').map(entry => getRail(props.projectPath, entry.id)))
  if (!isBuiltInRailId(railModelId.value) && !projectRails.value.some(rail => rail.id === railModelId.value)) railModelId.value = ''
}
const showRails = ref(localStorage.getItem('mtr-pack-studio:show-rails') === 'true')
watch(showRails, value => localStorage.setItem('mtr-pack-studio:show-rails', String(value)))
const renderStages: { value: RenderStage; label: ReturnType<typeof t> }[] = [
  {value:'EXTERIOR',label:t('stageExterior')}, {value:'INTERIOR',label:t('stageInterior')},
  {value:'INTERIOR_TRANSLUCENT',label:t('stageInteriorTranslucent')}, {value:'LIGHT',label:t('stageLight')},
  {value:'ALWAYS_ON_LIGHT',label:t('stageAlwaysOnLight')},
]
const storedRenderMode = localStorage.getItem('mtr-pack-studio:render-mode')
const renderMode = ref<PreviewRenderMode>(storedRenderMode === 'unlit' ? 'material' : storedRenderMode === 'material' || storedRenderMode === 'minecraft' ? storedRenderMode : 'studio')
watch(renderMode, value => localStorage.setItem('mtr-pack-studio:render-mode', value))
const viewportSettings = ref(loadViewportPreferences())
watch(viewportSettings, value => localStorage.setItem('mtr-pack-studio:viewport-settings', JSON.stringify(value)), {deep:true})
const inspector = ref<HTMLElement>()
const storedSceneHeight = Number(localStorage.getItem('mtr-pack-studio:scene-panel-height'))
const scenePanelHeight = ref(Number.isFinite(storedSceneHeight) && storedSceneHeight >= 120 ? storedSceneHeight : 270)
watch(scenePanelHeight, value => localStorage.setItem('mtr-pack-studio:scene-panel-height', String(value)))
let splitterPointer: number | undefined
function clampSceneHeight(value: number) {
  const available = inspector.value?.clientHeight ?? 600
  return Math.max(120, Math.min(value, Math.max(120, available - 140)))
}
function startSceneResize(event: PointerEvent) {
  if (event.button !== 0) return
  splitterPointer = event.pointerId
  ;(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId)
  event.preventDefault()
}
function moveSceneResize(event: PointerEvent) {
  if (splitterPointer !== event.pointerId || !inspector.value) return
  scenePanelHeight.value = clampSceneHeight(event.clientY - inspector.value.getBoundingClientRect().top)
}
function stopSceneResize(event: PointerEvent) {
  if (splitterPointer !== event.pointerId) return
  splitterPointer = undefined
  const target = event.currentTarget as HTMLElement
  if (target.hasPointerCapture(event.pointerId)) target.releasePointerCapture(event.pointerId)
}
function sceneResizeKey(event: KeyboardEvent) {
  if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return
  event.preventDefault()
  scenePanelHeight.value = clampSceneHeight(scenePanelHeight.value + (event.key === 'ArrowDown' ? 20 : -20))
}
const cameraView = ref<'perspective'|'front'|'back'|'left'|'right'|'top'>('perspective')
const showConsist = ref(false)
const history = new EditorHistory<TrainDefinition>({ normalize: trainHistorySnapshot })
let materialGesture: string | undefined
const historyTick = ref(0)
const canUndo = computed(() => { void historyTick.value; return !!train.value && (history.canUndo || history.hasChanges(train.value)) })
const canRedo = computed(() => { void historyTick.value; return !!train.value && history.canRedo && !history.hasChanges(train.value) })
const tab = ref<Tab>('general')
const assets = ref<Record<string, AssetDefinition>>({})
const importing = ref(false)
const loading = ref(true)
const loadFailed = ref(false)
const assetsLoading = ref(false)
const resourcesLoading = ref(false)
const resourceDone = ref(0)
const resourceTotal = ref(0)
const viewportReady = ref(false)
const mountViewport = ref(false)
const previewDone = ref(0)
const previewTotal = ref(0)
const carriageQuery = ref('')
const partQuery = ref('')
const treeTab = ref<'model' | 'materials'>('model')
function loadViewFlags() {
  try { const saved = JSON.parse(localStorage.getItem('mtr-pack-studio:view-flags') || '{}'); return Object.fromEntries((['studio','material','minecraft'] as const).map(mode=>[mode,{grid:typeof saved?.[mode]?.grid==='boolean'?saved[mode].grid:mode==='studio',wireframe:saved?.[mode]?.wireframe===true}])) as Record<PreviewRenderMode,{grid:boolean;wireframe:boolean}> } catch { return {studio:{grid:true,wireframe:false},material:{grid:false,wireframe:false},minecraft:{grid:false,wireframe:false}} }
}
const viewFlags = ref(loadViewFlags())
watch(viewFlags, value=>localStorage.setItem('mtr-pack-studio:view-flags',JSON.stringify(value)),{deep:true})
const showGrid = computed({get:()=>viewFlags.value[renderMode.value].grid,set:value=>{viewFlags.value[renderMode.value].grid=value}})
const wireframe = computed({get:()=>viewFlags.value[renderMode.value].wireframe,set:value=>{viewFlags.value[renderMode.value].wireframe=value}})
const viewMode = ref<'single'|'consist'>('single')
const simulateRules = ref(false)
const selectedInstance = ref(0)
const dragIndex = ref<number>()
const consistKeys = new WeakMap<object, number>()
let nextConsistKey = 0
function consistKey(instance: object) { let key = consistKeys.get(instance); if (!key) { key = ++nextConsistKey; consistKeys.set(instance, key) } return key }
const thumbnails = ref<Record<string,string>>({})
const viewport = ref<{ fitView: () => void }>()
const editorRoot = ref<HTMLElement>()
let timer: number | undefined
let hydrating = true
let alive = true
let operationPromise: Promise<void> | undefined
const thumbnailJobs = new Map<string, Promise<void>>()
const queue = new SaveQueue(async () => {
  if (!train.value) return
  const snapshot = JSON.parse(JSON.stringify(train.value)) as TrainDefinition
  const updated = await updateTrain(props.projectPath,snapshot,snapshot.revision)
  hydrating = true; train.value.revision = updated.revision; hydrating = false
  emit('changed',{...props.entry,name:updated.name,updatedAt:Date.now()})
})
const carriage = computed(() => train.value?.carriages.find(item => item.id === selectedCarriageId.value))
const modelOffsetAxes = ['axisX', 'axisY', 'axisZ'] as const

function updateModelOffset(axis: number, input: HTMLInputElement) {
  const car = carriage.value
  if (!car) return
  const value = input.value === '' && !input.validity.badInput ? 0 : input.valueAsNumber
  if (!Number.isFinite(Math.fround(value))) {
    input.value = String(car.modelOffset?.[axis] ?? 0)
    return
  }
  const offset = car.modelOffset ?? [0, 0, 0]
  offset[axis] = value
  car.modelOffset = offset
}

function previewModelTransform(layer: ModelLayer, offset: CarriageDefinition['modelOffset']): ModelTransform | undefined {
  if (!offset?.some(value => value !== 0)) return layer.transform
  const [x, y, z] = layer.transform?.translation ?? [0, 0, 0]
  return {
    // Preview geometry is reflected along X. Model offsets follow the viewport axes.
    translation: [x - offset[0], y + offset[1], z + offset[2]],
    rotation: layer.transform?.rotation ?? [0, 0, 0],
    scale: layer.transform?.scale ?? [1, 1, 1],
  }
}

const layers = computed(() => carriage.value ? [...carriage.value.bodyModels, ...carriage.value.bogie1Models, ...carriage.value.bogie2Models] : [])
const selectedLayer = computed(() => layers.value.find(item => item.id === selectedLayerId.value))
const selectedAsset = computed(() => selectedLayer.value ? assets.value[selectedLayer.value.assetId] : undefined)
const selectedPartIds = computed(() => partSelectionIds(selectedAsset.value?.parts, selectedPartId.value))
const selectedDoorTarget = computed<DoorPreviewTarget | undefined>(() => {
  const layer = selectedLayer.value
  const part = selectedAsset.value?.parts.find(item => item.id === selectedPartId.value)
  if (!layer || !part || !carriage.value?.bodyModels.some(model => model.id === layer.id)) return
  return { layerId: layer.id, assetId: layer.assetId, partIds: selectedPartIds.value, name: part.name }
})
const thumbnailModelSignature = computed(() => carriage.value && layers.value.length && layers.value.every(layer => !!assets.value[layer.assetId]) ? carriageThumbnailSignature(carriage.value,assets.value) : undefined)
const hasModels = (car:CarriageDefinition) => !!(car.bodyModels.length+car.bogie1Models.length+car.bogie2Models.length)
const previewInstances = computed(() => !train.value ? [] : viewMode.value==='consist' ? arrangeConsist(train.value) : carriage.value ? [{carriage:carriage.value,index:0,z:0,reversed:false}] : [])
const viewportAssets = computed<PreviewLayer[]>(() => previewInstances.value.flatMap(instance => {
  const car=instance.carriage; const count=previewInstances.value.length; const position=instance.index+1
  return ([{models:car.bodyModels,offset:0},{models:car.bogie1Models,offset:car.bogie1Position},{models:car.bogie2Models,offset:car.bogie2Position}]).flatMap(group=>group.models.map(layer=>({
    key:`${instance.index}:${layer.id}`,assetId:layer.assetId,layerId:layer.id,carriageId:car.id,visible:layer.visible,z:instance.z,reversed:instance.reversed,bogieOffset:group.offset,flipV:layer.flipTextureV,legacyUvCorrection:assets.value[layer.assetId]?.legacyUvCorrection,bindings:layer.materialBindings,
    transform: previewModelTransform(layer, car.modelOffset), partTransforms: layer.partTransforms, renderStage:layer.renderStage, partRenderStages:layer.partRenderStages,
    hiddenParts:[...(layer.hiddenParts || []), ...(simulateRules.value ? (assets.value[layer.assetId]?.parts||[]).filter(part=>!matchesPlacement(layer.partRules[part.id]||car.placement,position,count)).map(part=>part.id) : [])],
  })))
}))
const viewportGuides=computed(()=>previewInstances.value.map(item=>({key:`${item.index}:${item.carriage.id}`,length:item.carriage.length,width:item.carriage.width,z:item.z,reversed:item.reversed})))
const filteredCarriages = computed(() => train.value?.carriages.filter(item => item.name.toLowerCase().includes(carriageQuery.value.toLowerCase())) || [])
const triangleCount = computed(() => layers.value.reduce((sum,layer) => sum+(assets.value[layer.assetId]?.parts.reduce((count,part)=>count+part.triangleCount,0)||0),0))
const slotGroups = computed(() => carriage.value ? [
  { key: 'body' as const, label: t('body'), layers: carriage.value.bodyModels },
  { key: 'bogie1' as const, label: t('frontBogie'), layers: carriage.value.bogie1Models },
  { key: 'bogie2' as const, label: t('rearBogie'), layers: carriage.value.bogie2Models },
] : [])
const selectedPartRuleCount = computed(() => selectedPartIds.value.filter(id => selectedLayer.value?.partRules[id]).length)
const placementRule = computed<CarPlacementRule | undefined>(() => {
  if (!selectedPartId.value || !selectedLayer.value) return carriage.value?.placement
  const rules = selectedLayer.value.partRules
  return selectedPartIds.value.map(id => rules[id]).find(rule => rule !== undefined)
})
const selectedPartRenderStage = computed(() => {
  const stages = new Set(selectedPartIds.value.map(id => selectedLayer.value?.partRenderStages?.[id] || ''))
  return stages.size > 1 ? 'mixed' : (stages.values().next().value || '')
})
async function load() {
  try {
    loadFailed.value=false;loading.value=true
    hydrating=true;train.value=await getTrain(props.projectPath,props.entry.id);selectedCarriageId.value=train.value.carriages[0]?.id||''
    history.reset(train.value);historyTick.value++;loading.value=false;void loadResources();await nextTick();emit('status','saved');emit('ready')
    requestAnimationFrame(()=>{if(alive)mountViewport.value=true})
  } catch(cause){loadFailed.value=true;emit('error',message(cause));emit('status','failed')}
  finally{hydrating=false;loading.value=false}
}
async function loadResources() {
  const all=train.value?.carriages.flatMap(car=>[...car.bodyModels,...car.bogie1Models,...car.bogie2Models])||[]
  const ids=[...new Set(all.map(layer=>layer.assetId))].filter(id=>!assets.value[id])
  const covers=(train.value?.carriages||[]).filter(car=>hasModels(car)&&car.thumbnailHash&&!thumbnails.value[car.id])
  resourceDone.value=0;resourceTotal.value=ids.length+covers.length+1;resourcesLoading.value=true;assetsLoading.value=ids.length>0
  const step=()=>{resourceDone.value++}
  const metadata=Promise.all(ids.map(async id=>{try{const asset=await getModelAsset(id);if(alive)assets.value[id]=asset}catch(cause){emit('error',message(cause))}finally{step()}})).finally(()=>{assetsLoading.value=false})
  const rails=loadProjectRails().catch(cause=>emit('error',message(cause))).finally(step)
  const coverTasks = covers.map(async car => {
    const hash = car.thumbnailHash!
    try {
      const bytes = await getImageAsset(hash)
      const current = train.value?.carriages.find(item => item.id === car.id)
      if (alive && current?.thumbnailHash === hash && !thumbnails.value[car.id]) {
        thumbnails.value[car.id] = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
      }
    } catch (cause) { emit('error', message(cause)) }
    finally { step() }
  })
  await Promise.all([metadata, rails, ...coverTasks]);resourcesLoading.value=false
}
async function loadAssets(){await loadResources()}
watch(train,()=>{if(!hydrating)scheduleSave()},{deep:true,flush:'sync'})
watch(selectedCarriageId,()=>{selectedLayerId.value='';selectedPartId.value='';selectedInstanceKey.value=''},{flush:'sync'})
watch(selectedLayerId,()=>{selectedPartId.value=''},{flush:'sync'})
onMounted(()=>{void load();window.addEventListener('keydown',editorShortcut)})
onBeforeUnmount(()=>{alive=false;window.removeEventListener('keydown',editorShortcut);if(timer)window.clearTimeout(timer);if(materialGesture)void flush().catch(()=>{});Object.values(thumbnails.value).forEach(url=>URL.revokeObjectURL(url))})
function scheduleSave(){queue.markDirty();emit('status','saving');if(timer)window.clearTimeout(timer);timer=undefined;if(!materialGesture)timer=window.setTimeout(()=>void flush().catch(()=>{}),800)}
async function flush(){ if(operationPromise)await operationPromise; await flushEdits() }
async function flushEdits(){
  if(timer)window.clearTimeout(timer);timer=undefined
  try{await Promise.all([...thumbnailJobs.values()]);if(train.value){history.record(train.value);historyTick.value++}await queue.flush();emit('status','saved')}
  catch(cause){emit('status','failed');emit('error',message(cause));throw cause}
}
async function immediate(action:()=>void){if(train.value)history.record(train.value);action();await flush()}
function perform(action:()=>void){if(importing.value)return;void immediate(action).catch(()=>{})}
async function back(){try{await flush();for(const id of replacedAssetCandidates)await pruneReplacedModel(id);emit('back')}catch{/* keep the editor open */}}
async function focusIssue(issue:ValidationIssue){
  if(issue.carriageId)selectedCarriageId.value=issue.carriageId
  const field=issue.field||'';tab.value=field.includes('placement')||field.includes('partRules')?'placement':/model|asset|texture|material/i.test(field)?'models':field.includes('mtr3')?'mtr3':'general'
  const matching=layers.value.find(layer=>layer.id===issue.layerId||field.includes(layer.id));if(matching)selectedLayerId.value=matching.id
  if(field.startsWith('partRules.'))selectedPartId.value=field.slice('partRules.'.length)
  if(field.includes('material'))treeTab.value='materials'
  await nextTick();const input=editorRoot.value?.querySelector<HTMLInputElement>(`[data-field="${CSS.escape(field)}"]`);input?.focus();input?.scrollIntoView({block:'nearest'})
}
defineExpose({flush,focusIssue})
function uniqueId(base:string){const used=new Set(train.value?.carriages.map(car=>car.exportId));let value=base;let n=2;while(used.has(value))value=`${base}_${n++}`;return value}
function addCarriage(){perform(()=>{if(!train.value)return;const number=train.value.carriages.length+1;const item:CarriageDefinition={id:crypto.randomUUID(),exportId:uniqueId(`carriage_${number}`),name:`${t('carriage')} ${number}`,length:20,width:3,bogie1Position:7,bogie2Position:-7,couplingPadding1:0,couplingPadding2:0,end1:{gangway:false,barrier:false},end2:{gangway:false,barrier:false},placement:{preset:'all',offset:0,whitelist:'',blacklist:''},bodyModels:[],bogie1Models:[],bogie2Models:[]};train.value.carriages.push(item);selectedCarriageId.value=item.id})}
function duplicateCarriage(){perform(()=>{if(!train.value||!carriage.value)return;const copy=JSON.parse(JSON.stringify(carriage.value)) as CarriageDefinition;copy.id=crypto.randomUUID();copy.name+=` ${t('copySuffix')}`;copy.exportId=uniqueId(`${copy.exportId}_copy`);for(const layer of [...copy.bodyModels,...copy.bogie1Models,...copy.bogie2Models])layer.id=crypto.randomUUID();train.value.carriages.push(copy);selectedCarriageId.value=copy.id;void loadAssets()})}
function removeCarriage(){perform(()=>{if(!train.value||!carriage.value||train.value.carriages.length===1)return;const id=carriage.value.id;train.value.carriages=train.value.carriages.filter(item=>item.id!==id);train.value.previewConsist=train.value.previewConsist.filter(item=>item.carriageId!==id);selectedCarriageId.value=train.value.carriages[0]!.id})}
function moveCarriage(direction:-1|1){perform(()=>{if(!train.value||!carriage.value)return;const index=train.value.carriages.indexOf(carriage.value);const next=index+direction;if(next<0||next>=train.value.carriages.length)return;[train.value.carriages[index],train.value.carriages[next]]=[train.value.carriages[next]!,train.value.carriages[index]!]})}
function selectLayer(layer:ModelLayer){selectedLayerId.value=layer.id;selectedPartId.value='';selectedInstanceKey.value='';tab.value='models'}
function selectPart(partId:string,layerId=selectedLayerId.value,carriageId=selectedCarriageId.value,instanceKey=''){selectedCarriageId.value=carriageId;selectedLayerId.value=layerId;selectedPartId.value=partId;selectedInstanceKey.value=instanceKey}
function clearSelection(){selectedLayerId.value='';selectedPartId.value='';selectedInstanceKey.value=''}
function selectTree(layerId:string,partId?:string){const layer=layers.value.find(item=>item.id===layerId);if(!layer)return;if(partId)selectPart(partId,layerId);else selectLayer(layer)}
function toggleVisibility(layerId:string|null,partIds?:string[]){perform(()=>{
  if(!layerId){const visible=!layers.value.some(layer=>layer.visible);for(const layer of layers.value)layer.visible=visible;return}
  const layer=layers.value.find(item=>item.id===layerId);if(!layer)return
  if(!partIds){layer.visible=!layer.visible;return}
  const hidden=new Set(layer.hiddenParts||[]);const hide=layer.visible&&partIds.some(id=>!hidden.has(id));if(!hide)layer.visible=true
  for(const id of partIds)hide?hidden.add(id):hidden.delete(id);layer.hiddenParts=[...hidden]
})}
async function travelHistory(direction:'undo'|'redo'){
  if(!train.value||importing.value)return
  if(timer)window.clearTimeout(timer);timer=undefined
  try{await Promise.all([...thumbnailJobs.values()]);await queue.flush();const restored=history[direction](train.value);historyTick.value++;if(!restored)return
    restored.revision=train.value.revision;for(const car of restored.carriages){const previous=train.value.carriages.find(item=>item.id===car.id);car.thumbnailHash=hasModels(car)?previous?.thumbnailHash:undefined;car.thumbnailModelSignature=hasModels(car)?previous?.thumbnailModelSignature:undefined;if(!hasModels(car)&&thumbnails.value[car.id]){URL.revokeObjectURL(thumbnails.value[car.id]!);delete thumbnails.value[car.id]}}
    hydrating=true;train.value=restored;hydrating=false;if(!restored.carriages.some(car=>car.id===selectedCarriageId.value))selectedCarriageId.value=restored.carriages[0]?.id||''
    if(!layers.value.some(layer=>layer.id===selectedLayerId.value))selectedLayerId.value=''
    queue.markDirty();emit('status','saving');await loadAssets();await queue.flush();emit('status','saved')
  }catch(cause){emit('error',message(cause));emit('status','failed')}
}
function editorShortcut(event:KeyboardEvent){
  if(importing.value||loading.value)return
  const input=event.target instanceof HTMLElement&&!!event.target.closest('input,textarea,select,[contenteditable=true]')
  if(input)return
  const key=event.key.toLowerCase()
  if((event.ctrlKey||event.metaKey)&&(key==='z'||key==='y')){event.preventDefault();void travelHistory(key==='y'||event.shiftKey?'redo':'undo');return}
  if(event.ctrlKey||event.metaKey||event.altKey)return
  if(key==='f')viewport.value?.fitView()
}
function updateTags(event:Event){if(train.value)train.value.tags=(event.target as HTMLInputElement).value.split(',').map(value=>value.trim()).filter(Boolean)}
function setPartOverride(enabled: boolean) {
  if (!selectedLayer.value || !carriage.value) return
  const rules = selectedLayer.value.partRules
  for (const id of selectedPartIds.value) {
    if (enabled) rules[id] ??= { ...carriage.value.placement }
    else delete rules[id]
  }
}
function editPlacement<K extends keyof CarPlacementRule>(field: K, value: CarPlacementRule[K]) {
  if (!carriage.value) return
  if (!selectedPartId.value || !selectedLayer.value) {
    carriage.value.placement[field] = value
    return
  }
  const rules = selectedLayer.value.partRules
  for (const id of selectedPartIds.value) {
    rules[id] ??= { ...carriage.value.placement }
    rules[id][field] = value
  }
}
function removeLayer(layer:ModelLayer){perform(()=>{for(const group of slotGroups.value){const index=group.layers.indexOf(layer);if(index>=0)group.layers.splice(index,1)}if(selectedLayerId.value===layer.id)selectedLayerId.value='';const car=carriage.value;if(car&&!hasModels(car)){if(thumbnails.value[car.id]){URL.revokeObjectURL(thumbnails.value[car.id]!);delete thumbnails.value[car.id]}car.thumbnailHash=undefined;car.thumbnailModelSignature=undefined}})}
function addModel(slot:'body'|'bogie1'|'bogie2',replace?:ModelLayer){
  operationPromise=addModelImpl(slot,replace).finally(()=>{operationPromise=undefined});return operationPromise
}
async function openAssetPicker(value:NonNullable<typeof picker.value>){
  const request = ++catalogRequest
  assetQuery.value='';picker.value=value;catalogLoading.value=true
  try {
    if(value.kind==='model') { const models=await listModelAssets(props.projectPath);if(request===catalogRequest)catalog.value.models=models }
    else { const assets=await listAssets(props.projectPath);if(request===catalogRequest)catalog.value=assets }
  } catch(cause) { if(request===catalogRequest)emit('error',message(cause)) }
  finally { if(request===catalogRequest)catalogLoading.value=false }
}
function applyAddedModel(slot:'body'|'bogie1'|'bogie2',asset:AssetDefinition,replace?:ModelLayer){
  const group=slotGroups.value.find(item=>item.key===slot)!.layers;const added=group.at(-1)!
  if(replace){const index=group.findIndex(item=>item.id===replace.id);added.id=replace.id;added.name=replace.name;added.visible=replace.visible;added.flipTextureV=replace.flipTextureV;added.transform=replace.transform;added.renderStage=replace.renderStage;const materialIds=new Set(asset.materials.map(item=>item.id));const partIds=new Set(asset.parts.map(item=>item.id));added.hiddenParts=(replace.hiddenParts||[]).filter(id=>partIds.has(id));added.partTransforms=Object.fromEntries(Object.entries(replace.partTransforms||{}).filter(([id])=>partIds.has(id)));added.partRenderStages=Object.fromEntries(Object.entries(replace.partRenderStages||{}).filter(([id])=>partIds.has(id)));added.materialBindings=replace.materialBindings.filter(item=>materialIds.has(item.materialId));added.partRules=Object.fromEntries(Object.entries(replace.partRules).filter(([id])=>partIds.has(id)));if(index>=0){group.pop();group.splice(index,1,added)}}
  selectedLayerId.value=added.id
}
const replacedAssetCandidates=new Set<string>()
function queueReplacedModel(previousId:string|undefined,nextId:string){if(previousId&&previousId!==nextId&&!previousId.startsWith('fixture-'))replacedAssetCandidates.add(previousId)}
async function pruneReplacedModel(previousId:string){
  try{
    const old=(await listAssets(props.projectPath)).models.find(item=>item.id===previousId)
    if(old&&!old.references.length){await deleteAsset('model',previousId);delete assets.value[previousId]}
  }catch(cause){emit('error',message(cause))}
}
async function useAsset(id:string){
  const target=picker.value;if(!target||!train.value)return
  picker.value=undefined;importing.value=true
  try{
    if(target.kind==='model'){
      const asset=await getModelAsset(id);await flushEdits()
      const updated=await attachModelAsset(props.projectPath,train.value.id,carriage.value!.id,target.slot,id,train.value.revision)
      hydrating=true;train.value=updated;assets.value[id]=asset;hydrating=false
      applyAddedModel(target.slot,asset,target.replace);await flushEdits();queueReplacedModel(target.replace?.assetId,id);emit('changed',{...props.entry,updatedAt:Date.now()})
    }else{setTextureHash(target.materialId,target.channel,id);await flushEdits()}
  }catch(cause){emit('error',message(cause));emit('status','failed')}
  finally{importing.value=false;hydrating=false}
}
async function addModelImpl(slot:'body'|'bogie1'|'bogie2',replace?:ModelLayer){
  if(!train.value||!carriage.value||importing.value)return
  importing.value=true
  try{
    const path=await chooseModelFile();if(!path)return
    await flushEdits();const trainId=train.value.id;const carriageId=carriage.value.id
    const overrides:Record<string,string>={};let analysis=await analyzeModelImport(path,overrides)
    while(analysis.missingDependencies.length){for(const missing of analysis.missingDependencies){const name=missing.split(/[\\/]/).pop()||missing;const resolved=await chooseModelDependency(name);if(!resolved)throw new Error(`${t('missingDependencies')}: ${name}`);overrides[name]=resolved}analysis=await analyzeModelImport(path,overrides)}
    const result=await importModel(trainId,carriageId,slot,path,overrides,train.value.revision)
    hydrating=true;train.value=result.train;assets.value[result.asset.id]=result.asset;hydrating=false
    applyAddedModel(slot,result.asset,replace);await loadAssets();await flushEdits();queueReplacedModel(replace?.assetId,result.asset.id);emit('changed',{...props.entry,updatedAt:Date.now()})
  }catch(cause){emit('error',message(cause));emit('status','failed')}finally{importing.value=false;hydrating=false}
}
function replaceTexture(materialId:string,channel?:TextureChannel){operationPromise=replaceTextureImpl(materialId,channel).finally(()=>{operationPromise=undefined});return operationPromise}
async function replaceTextureImpl(materialId:string,channel?:TextureChannel){
  if(!selectedLayer.value||importing.value)return
  importing.value=true
  try{const path=await chooseTextureFile();if(!path)return;await flushEdits();const hash=await importTextureFile(path);setTextureHash(materialId,channel,hash);await flushEdits()}
  catch(cause){emit('error',message(cause))}finally{importing.value=false}
}
function setTextureHash(materialId:string,channel:TextureChannel|undefined,hash:string){
  const layer=selectedLayer.value;if(!layer)return
  let binding=layer.materialBindings.find(item=>item.materialId===materialId);if(!binding){binding={materialId};layer.materialBindings.push(binding)}
  if(channel){binding.properties ||= {};binding.properties.maps ||= {};binding.properties.maps[channel]=hash;if(channel==='metalness'||channel==='roughness')binding.properties[channel]=1;if(channel==='emissive')binding.properties.emissive=[1,1,1]}
  else binding.textureAssetId=hash
}
function editMaterial(materialId:string,properties:MaterialProperties,commit=true){
  const layer=selectedLayer.value
  if(importing.value||!layer||!train.value)return
  const gesture=`${layer.id}:${materialId}`
  if(materialGesture!==gesture){history.record(train.value);historyTick.value++;materialGesture=gesture}
  const binding=layer.materialBindings.find(item=>item.materialId===materialId)
  if(binding)binding.properties=properties
  else layer.materialBindings.push({materialId,properties})
  if(commit){materialGesture=undefined;void flush().catch(()=>{})}
}
function resetTexture(materialId:string){perform(()=>{if(selectedLayer.value)selectedLayer.value.materialBindings=selectedLayer.value.materialBindings.filter(item=>item.materialId!==materialId)})}
function setPartRenderStage(value: string) {
  const layer = selectedLayer.value
  if (!layer) return
  layer.partRenderStages ||= {}
  for (const id of selectedPartIds.value) {
    if (value) layer.partRenderStages[id] = value as RenderStage
    else delete layer.partRenderStages[id]
  }
}
function addInstance(){showConsist.value=true;perform(()=>{if(train.value&&carriage.value){train.value.previewConsist.push({carriageId:carriage.value.id,reversed:false});selectedInstance.value=train.value.previewConsist.length-1;viewMode.value='consist'}})}
function moveInstance(from:number,to:number){perform(()=>{if(!train.value||to<0||to>=train.value.previewConsist.length||from===to)return;const[item]=train.value.previewConsist.splice(from,1);train.value.previewConsist.splice(to,0,item!);selectedInstance.value=to})}
function removeInstance(){perform(()=>{train.value?.previewConsist.splice(selectedInstance.value,1);selectedInstance.value=Math.max(0,selectedInstance.value-1)})}
function reverseInstance(){perform(()=>{const item=train.value?.previewConsist[selectedInstance.value];if(item)item.reversed=!item.reversed})}
function dropInstance(index:number){if(dragIndex.value!==undefined)moveInstance(dragIndex.value,index);dragIndex.value=undefined}
function onThumbnail(id: string, signature: string, bytes: Uint8Array) {
  const key = JSON.stringify([id, signature])
  if (thumbnailJobs.has(key)) return

  const job = (async () => {
    try {
      const current = train.value?.carriages.find(item => item.id === id)
      if (!current || signature !== carriageThumbnailSignature(current, assets.value)) return
      const hash = await storeImageBytes(bytes)
      if (!alive) return

      const car = train.value?.carriages.find(item => item.id === id)
      if (!car || signature !== carriageThumbnailSignature(car, assets.value)) return
      if (car.thumbnailHash !== hash || !thumbnails.value[id]) {
        if (thumbnails.value[id]) URL.revokeObjectURL(thumbnails.value[id])
        thumbnails.value[id] = URL.createObjectURL(new Blob([bytes.slice().buffer], { type: 'image/png' }))
      }
      car.thumbnailHash = hash
      car.thumbnailModelSignature = signature
    } catch (cause) { emit('error', message(cause)) }
  })()
  thumbnailJobs.set(key, job)
  void job.finally(() => thumbnailJobs.delete(key))
}
function message(cause:unknown){return cause instanceof Error?cause.message:String(cause)}
</script>
<template>
  <fieldset v-if="train" ref="editorRoot" class="train-editor" :disabled="importing || loading">
    <header class="editor-toolbar">
      <div class="tool-group history-tools"><button :disabled="!canUndo" :title="`${t('undo')} (Ctrl+Z)`" @click="travelHistory('undo')"><Undo2 :size="17" /><span>{{ t('undo') }}</span></button><button :disabled="!canRedo" :title="`${t('redo')} (Ctrl+Shift+Z)`" @click="travelHistory('redo')"><Redo2 :size="17" /><span>{{ t('redo') }}</span></button></div>

      <div class="tool-group view-tools"><label class="camera-picker"><Box :size="17" /><select v-model="cameraView" :aria-label="t('perspective')"><option v-for="view in (['perspective','front','back','left','right','top'] as const)" :key="view" :value="view">{{ t(view==='back'?'viewBack':view) }}</option></select></label><button :class="{active:showGrid}" @click="showGrid=!showGrid"><Grid3X3 :size="17" /><span>{{ t('grid') }}</span></button><button :class="{active:showRails}" :aria-pressed="showRails" @click="showRails=!showRails"><TrainTrack :size="17" /><span>{{ t('showRails') }}</span></button><button :class="{active:wireframe}" @click="wireframe=!wireframe"><BoxSelect :size="17" /><span>{{ t('wireframe') }}</span></button><button @click="viewport?.fitView()"><Maximize :size="17" /><span>{{ t('fitView') }}</span></button></div>
      <ViewportModeControls v-model:mode="renderMode" v-model:settings="viewportSettings[renderMode]" v-model:show-grid="showGrid" v-model:wireframe="wireframe" />
      <div class="tool-spacer" /><button class="editor-export" @click="emit('export')"><Upload :size="18" />{{ t('exportPack') }}</button>
    </header>
    <div v-if="resourcesLoading" class="editor-load-strip"><LoadingProgress :label="t('loadingAssets')" :current="resourceDone" :total="resourceTotal" /></div>
    <div class="editor-body">
      <aside class="carriage-panel">
        <div class="train-identity"><div class="train-thumbnail"><img :src="thumbnails[selectedCarriageId] || '/images/train-placeholder.svg'" alt="" /></div><div><strong>{{ train.name }}</strong><span>{{ train.exportId }}</span></div></div>
        <label class="carriage-search"><Search :size="15" /><input v-model="carriageQuery" :placeholder="t('searchCarriages')" /></label>
        <div class="panel-heading"><strong>{{ t('carriages') }}</strong><button @click="addCarriage"><Plus :size="15" />{{ t('add') }}</button></div>
        <TransitionGroup name="carriage-order" tag="div" class="carriage-cards">
          <button v-for="item in filteredCarriages" :key="item.id" :class="['carriage-card',{active:item.id===selectedCarriageId}]" @click="selectedCarriageId=item.id">
            <span class="carriage-preview"><img :src="thumbnails[item.id] || '/images/train-placeholder.svg'" alt="" /></span><span class="carriage-copy"><strong>{{ item.name }}</strong><small>{{ item.exportId }} · {{ item.length }} m</small></span><span class="carriage-number">{{ train.carriages.indexOf(item) + 1 }}</span>
          </button>
        </TransitionGroup>
        <div class="carriage-actions"><button :title="t('moveUp')" @click="moveCarriage(-1)"><ArrowUp :size="16" /></button><button :title="t('moveDown')" @click="moveCarriage(1)"><ArrowDown :size="16" /></button><button :title="t('duplicate')" @click="duplicateCarriage"><Copy :size="16" /><span>{{ t('duplicate') }}</span></button><button :title="t('delete')" :disabled="train.carriages.length===1" @click="removeCarriage"><Trash2 :size="16" /><span>{{ t('delete') }}</span></button></div>
      </aside>

      <main :class="['editor-center',{'with-consist':showConsist}]">
        <section class="viewport-panel"><ModelViewport v-if="mountViewport && !assetsLoading" ref="viewport" :assets="viewportAssets" :guides="viewportGuides" :selected-part-ids="selectedPartIds" :door-offsets="editorMode === 'animation' ? doorOffsets : undefined" :selected-layer="selectedLayerId" :selected-instance-key="selectedInstanceKey" :render-mode="renderMode" :settings="viewportSettings[renderMode]" :camera-view="cameraView" :show-rails="showRails" :preview-rail="previewRail" :built-in-rail-id="isBuiltInRailId(railModelId) ? railModelId : ''" :show-grid="showGrid" :wireframe="wireframe" :vehicle-lights-on="vehicleLightsOn" :thumbnail-carriage-id="editorMode === 'model' && viewMode==='single' && !simulateRules && !importing && !picker ? selectedCarriageId : undefined" :thumbnail-model-signature="thumbnailModelSignature" :thumbnail-saved-signature="carriage?.thumbnailHash ? carriage.thumbnailModelSignature : undefined" @select="selection=>selectPart(selection.partId,selection.layerId,selection.carriageId,selection.instanceKey)" @clear-selection="clearSelection" @error="emit('error',$event)" @thumbnail="onThumbnail" @progress="(done,total)=>{if(done===0)viewportReady=false;previewDone=done;previewTotal=total}" @ready="viewportReady=true" /><div v-if="assetsLoading || !viewportReady" class="viewport-loading"><LoadingProgress :label="assetsLoading?t('loadingAssets'):t('loadingPreview')" :current="assetsLoading?resourceDone:previewDone" :total="assetsLoading?resourceTotal:previewTotal" /></div><div v-if="renderMode==='minecraft'" :class="['environment-caption',{'with-warning':selectedAsset?.warnings.length}]" :title="t('minecraftPreviewHint')">{{ t('minecraftScale') }}</div><select v-model="editorMode" class="editor-mode" :aria-label="t('editorMode')"><option value="model">{{ t('modelMode') }}</option><option value="animation">{{ t('animationMode') }}</option></select><div v-if="selectedAsset?.warnings.length" class="model-warning"><AlertTriangle :size="15" />{{ selectedAsset.warnings.join(' ') }}</div></section>
        <section v-if="showConsist" class="consist-panel"><div class="consist-heading"><select v-model="viewMode" :aria-label="t('previewConsist')"><option value="single">{{ t('singleCarriage') }}</option><option value="consist">{{ t('previewConsist') }}</option></select><button :class="{active:simulateRules}" @click="simulateRules=!simulateRules">{{ t('simulateRules') }}</button><button @click="addInstance"><Plus :size="13" />{{ t('addSelectedCarriage') }}</button><span class="tool-spacer" /><button :disabled="!train.previewConsist[selectedInstance]" :title="t('reverseCarriage')" @click="reverseInstance"><RotateCw :size="14" /></button><button :disabled="selectedInstance===0" :title="t('moveUp')" @click="moveInstance(selectedInstance,selectedInstance-1)"><ArrowLeft :size="14" /></button><button :disabled="selectedInstance>=train.previewConsist.length-1" :title="t('moveDown')" @click="moveInstance(selectedInstance,selectedInstance+1)"><ChevronRight :size="14" /></button><button :disabled="!train.previewConsist.length" :title="t('delete')" @click="removeInstance"><Trash2 :size="14" /></button></div><TransitionGroup name="consist-order" tag="div" class="consist-items"><button v-for="(instance,index) in train.previewConsist" :key="consistKey(instance)" draggable="true" :class="{active:selectedInstance===index}" @dragstart="dragIndex=index" @dragover.prevent @drop.prevent="dropInstance(index)" @click="selectedInstance=index;selectedCarriageId=instance.carriageId"><span>{{ index+1 }}</span>{{ train.carriages.find(item=>item.id===instance.carriageId)?.name }}<span>{{ instance.reversed ? '←' : '→' }}</span></button><small v-if="!train.previewConsist.length" key="empty">{{ t('emptyConsist') }}</small></TransitionGroup></section>
        <section class="hierarchy-panel">
          <div class="hierarchy-tabs"><button :class="{active:showConsist}" @click="showConsist=!showConsist">{{ t('showConsist') }}</button><button :class="{active:treeTab==='model'}" @click="treeTab='model'">{{ t('modelTree') }}</button><button :class="{active:treeTab==='materials'}" @click="treeTab='materials'">{{ t('materials') }}</button></div>
          <label class="tree-search"><Search :size="14" /><input v-model="partQuery" :placeholder="t('searchParts')" /></label>
          <ModelHierarchy v-if="treeTab==='model'" :storage-key="`mtr-pack-studio:tree:${projectPath}:${entry.id}:${selectedCarriageId}`" :name="carriage?.name || ''" :layers="layers" :assets="assets" :query="partQuery" :selected-layer="selectedLayerId" :selected-part="selectedPartId" @select="selectTree" @visibility="toggleVisibility" />
          <div v-else class="materials-list"><div v-if="!selectedAsset" class="tree-empty">{{ t('selectModelLayer') }}</div><template v-else><MaterialEditor v-for="material in selectedAsset.materials" :key="material.id" :material="material" :binding="selectedLayer?.materialBindings.find(item=>item.materialId===material.id)" @change="(properties,commit) => editMaterial(material.id,properties,commit)" @texture="replaceTexture(material.id,$event)" @pick="openAssetPicker({kind:'texture',materialId:material.id,channel:$event})" @reset="resetTexture(material.id)" /></template></div>
        </section>
        <footer class="editor-status"><span>{{ layers.length }} {{ t('modelLayers') }}</span><i /> <span>{{ triangleCount.toLocaleString() }} {{ t('triangles') }}</span><i /><span>{{ t('unitsMetres') }}</span><i /><span>+Z {{ t('forward') }}</span><button class="status-back" @click="back"><ArrowLeft :size="13" />{{ t('trains') }}</button><span class="status-right"><Grid3X3 :size="13" />{{ t('gridSize') }}</span></footer>
      </main>

      <aside ref="inspector" class="inspector" :style="{'--scene-panel-height': `${scenePanelHeight}px`}">
        <section class="scene-panel" :aria-label="t('sceneSettings')"><header class="scene-panel-title">{{ t('sceneSettings') }}</header><div class="scene-panel-content"><SceneSettingsPanel v-model:mode="renderMode" v-model:settings="viewportSettings[renderMode]" v-model:show-grid="showGrid" v-model:wireframe="wireframe" v-model:show-rails="showRails" v-model:rail-model-id="railModelId" :rail-options="projectRails" /></div></section>
        <div class="inspector-splitter" role="separator" aria-orientation="horizontal" :aria-label="t('resizeScenePanel')" :aria-valuenow="scenePanelHeight" :aria-valuemin="120" :aria-valuemax="Math.max(120,(inspector?.clientHeight ?? 600)-140)" tabindex="0" @pointerdown="startSceneResize" @pointermove="moveSceneResize" @pointerup="stopSceneResize" @pointercancel="stopSceneResize" @keydown="sceneResizeKey"><span /></div>
        <div class="inspector-properties">
        <DoorPreviewPanel :active="editorMode === 'animation'" :carriage-id="selectedCarriageId" :target="selectedDoorTarget" :body-layers="carriage?.bodyModels || []" @offsets="doorOffsets = $event" />
        <nav v-show="editorMode === 'model'" class="inspector-tabs"><button v-for="item in (['general','models','placement','mtr3'] as Tab[])" :key="item" :class="{active:tab===item}" @click="tab=item">{{ t(item === 'mtr3' ? 'mtr3Short' : item === 'models' ? 'modelsShort' : item === 'placement' ? 'placementShort' : item) }}</button></nav>
        <div v-show="editorMode === 'model'" class="inspector-content">
          <template v-if="tab==='general'"><section class="inspector-section"><h2>{{ t('train') }}</h2><label>{{ t('trainName') }}<input v-model="train.name" maxlength="80" /></label><label class="color-field">{{ t('color') }}<input type="color" :value="`#${train.color}`" @input="train.color=($event.target as HTMLInputElement).value.slice(1)" /><span class="color-value">#{{ train.color }}</span></label><label>{{ t('exportId') }}<input data-field="exportId" v-model="train.exportId" /></label><label>{{ t('description') }}<textarea v-model="train.description" rows="3" /></label><label>{{ t('tags') }}<input :value="train.tags.join(', ')" @change="updateTags" /></label></section><section v-if="carriage" class="inspector-section"><h2>{{ t('selectedCarriage') }}</h2><label>{{ t('fieldName') }}<input v-model="carriage.name" /></label><label>{{ t('exportId') }}<input v-model="carriage.exportId" /></label><div class="field-grid"><label>{{ t('length') }}<input data-field="length" min="0.1" v-model.number="carriage.length" type="number" step="0.1" /></label><label>{{ t('width') }}<input data-field="width" min="0.1" v-model.number="carriage.width" type="number" step="0.1" /></label><label>{{ t('bogie1') }}<input v-model.number="carriage.bogie1Position" type="number" step="0.1" /></label><label>{{ t('bogie2') }}<input v-model.number="carriage.bogie2Position" type="number" step="0.1" /></label><label>{{ t('frontCoupling') }}<input v-model.number="carriage.couplingPadding1" type="number" min="0" step="0.1" /></label><label>{{ t('rearCoupling') }}<input v-model.number="carriage.couplingPadding2" type="number" min="0" step="0.1" /></label></div>
            <fieldset class="model-offset">
              <legend>{{ t('modelOffset') }}</legend>
              <div class="field-grid">
                <label v-for="(axis, index) in modelOffsetAxes" :key="axis">
                  {{ t(axis) }}
                  <input type="number" step="0.01" :value="carriage.modelOffset?.[index] ?? 0"
                    @change="updateModelOffset(index, $event.target as HTMLInputElement)" />
                </label>
              </div>
            </fieldset>
            <label class="switch-row"><span>{{ t('frontGangway') }}</span><input v-model="carriage.end1.gangway" type="checkbox" /></label><label class="switch-row"><span>{{ t('rearGangway') }}</span><input v-model="carriage.end2.gangway" type="checkbox" /></label><label class="switch-row"><span>{{ t('frontBarrier') }}</span><input v-model="carriage.end1.barrier" type="checkbox" /></label><label class="switch-row"><span>{{ t('rearBarrier') }}</span><input v-model="carriage.end2.barrier" type="checkbox" /></label></section></template>
          <template v-else-if="tab==='models' && carriage"><section v-if="selectedLayer" class="inspector-section"><h2>{{ t('renderStage') }}</h2><p class="inspector-hint">{{ t('renderStageHint') }}</p><label>{{ t('modelLayer') }}<select :value="selectedLayer.renderStage || 'EXTERIOR'" @change="selectedLayer.renderStage=($event.target as HTMLSelectElement).value as RenderStage"><option v-for="stage in renderStages" :key="stage.value" :value="stage.value">{{ stage.label }}</option></select></label><label v-if="selectedPartId">{{ t('parts') }}<select :value="selectedPartRenderStage" @change="setPartRenderStage(($event.target as HTMLSelectElement).value)"><option v-if="selectedPartRenderStage === 'mixed'" value="mixed" disabled>{{ t('mixedPartSettings') }}</option><option value="">{{ t('inheritRenderStage') }}</option><option v-for="stage in renderStages" :key="stage.value" :value="stage.value">{{ stage.label }}</option></select></label><label class="switch-row"><span>{{ t('vehicleLights') }}</span><input v-model="vehicleLightsOn" type="checkbox" /></label></section><section v-for="group in slotGroups" :key="group.key" class="model-card"><div class="model-card-head"><h2>{{ group.label }}</h2><button :disabled="importing" @click="addModel(group.key)"><Upload :size="14" />{{ t('importNewModel') }}</button><button :disabled="importing" @click="openAssetPicker({kind:'model',slot:group.key})">{{ t('chooseFromLibrary') }}</button></div><div v-if="!group.layers.length" class="empty-slot"><FileBox :size="22" /><span>{{ t('noModelAssigned') }}</span></div><div v-for="layer in group.layers" :key="layer.id" :class="['model-layer-card',{active:layer.id===selectedLayerId}]" @click="selectLayer(layer)"><div class="layer-title"><button :aria-label="`${t('toggleVisibility')} ${layer.name}`" @click.stop="toggleVisibility(layer.id)"><component :is="layer.visible?Eye:EyeOff" :size="15" /></button><span><input v-model="layer.name" :aria-label="t('fieldName')" @click.stop /><small>{{ assets[layer.assetId]?.sourceFormat?.toUpperCase() }}</small></span><ChevronRight :size="15" /></div><label class="switch-row"><span><Eye :size="15" />{{ t('visible') }}</span><input :checked="layer.visible" type="checkbox" @change="toggleVisibility(layer.id)" /></label><label class="model-file">{{ t('modelFile') }}<input readonly :value="assets[layer.assetId]?.name || layer.name" /></label><label class="switch-row"><span>{{ t('flipV') }}</span><input v-model="layer.flipTextureV" type="checkbox" /></label><div class="layer-actions"><button @click.stop="addModel(group.key,layer)">{{ t('replaceModel') }}</button><button @click.stop="openAssetPicker({kind:'model',slot:group.key,replace:layer})">{{ t('chooseFromLibrary') }}</button><button :title="t('delete')" @click.stop="removeLayer(layer)"><Trash2 :size="13" /></button></div><button class="binding-row" @click.stop="selectedLayerId=layer.id;treeTab='materials'"><span>{{ t('materialBindings') }}</span><span>{{ assets[layer.assetId]?.materials?.length || 0 }} <ChevronRight :size="14" /></span></button><div v-if="assets[layer.assetId]?.warnings.length" class="inline-warning"><AlertTriangle :size="14" />{{ assets[layer.assetId]?.warnings[0] }}</div></div></section></template>
          <template v-else-if="tab==='placement'"><label v-if="selectedPartId" class="switch-row"><span>{{ t('overridePlacement') }}</span><input type="checkbox" :checked="selectedPartRuleCount === selectedPartIds.length" :indeterminate="selectedPartRuleCount > 0 && selectedPartRuleCount < selectedPartIds.length" @change="setPartOverride(($event.target as HTMLInputElement).checked)" /></label><p v-if="selectedPartId&&!placementRule" class="inspector-hint">{{ t('inheritsPlacement') }}</p><section v-if="placementRule" class="inspector-section"><h2>{{ selectedPartId ? t('partPlacement') : t('carriagePlacement') }}</h2><p class="inspector-hint">{{ selectedPartId ? t('partPlacementHint') : t('carriagePlacementHint') }}</p><label>{{ t('preset') }}<select :value="placementRule.preset" @change="editPlacement('preset',($event.target as HTMLSelectElement).value as CarPlacementRule['preset'])"><option value="all">{{ t('allCars') }}</option><option value="first">{{ t('firstCar') }}</option><option value="last">{{ t('lastCar') }}</option><option value="odd">{{ t('oddCars') }}</option><option value="even">{{ t('evenCars') }}</option><option value="every">{{ t('everyCars') }}</option><option value="custom">{{ t('custom') }}</option></select></label><div v-if="placementRule.preset==='every'" class="field-grid"><label>{{ t('interval') }}<input :value="placementRule.every" @input="editPlacement('every',($event.target as HTMLInputElement).valueAsNumber || undefined)" type="number" min="1" /></label><label>{{ t('offset') }}<input :value="placementRule.offset" @input="editPlacement('offset',($event.target as HTMLInputElement).valueAsNumber || 0)" type="number" /></label></div><template v-if="placementRule.preset==='custom'"><p class="inspector-hint">{{ t('advancedPlacementHint') }}</p><label>{{ t('whitelist') }}<input :value="placementRule.whitelist" @input="editPlacement('whitelist',($event.target as HTMLInputElement).value)" placeholder="1,-1,%2" /></label><label>{{ t('blacklist') }}<input :value="placementRule.blacklist" @input="editPlacement('blacklist',($event.target as HTMLInputElement).value)" placeholder="2,%4" /></label></template></section></template>
          <template v-else-if="tab==='mtr3'"><section class="inspector-section"><h2>{{ t('mtr3Compatibility') }}</h2><p class="inspector-hint">{{ t('mtr3Hint') }}</p><label>{{ t('baseTrainType') }}<input data-field="mtr3BaseTrainType" v-model="train.mtr3BaseTrainType" placeholder="sp1900" /></label><div class="compat-note"><AlertTriangle :size="17" /><span>{{ t('mtr3LengthHint') }}</span></div></section></template>
        </div>
        </div>
      </aside>
    </div>
    <div v-if="importing" class="editor-busy-progress"><LoadingProgress :label="t('importingAssets')" /></div>
  </fieldset>
  <div v-else class="editor-loading"><button v-if="loadFailed" @click="load">{{ t('retry') }}</button><LoadingProgress v-else :label="t('loadingTrain')" /></div>
  <div v-if="picker" class="asset-picker-scrim" @click.self="picker=undefined"><div class="asset-picker"><header><h2>{{ picker.kind==='model'?t('assetModels'):t('assetTextures') }}</h2><button @click="picker=undefined">{{ t('cancel') }}</button></header><label><Search :size="15" /><input v-model="assetQuery" :placeholder="t('searchAssets')" autofocus /></label><div class="asset-picker-items"><LoadingProgress v-if="catalogLoading" :label="t('loadingAssets')" /><template v-else><button v-for="item in pickerItems" :key="'id' in item?item.id:item.hash" @click="useAsset('id' in item?item.id:item.hash)"><Box v-if="picker.kind==='model'" :size="20" /><span><strong>{{ item.name }}</strong><small>{{ 'sourceFormat' in item?item.sourceFormat.toUpperCase():`${item.width} × ${item.height}` }}</small></span></button><p v-if="!pickerItems.length">{{ picker.kind==='model'?t('noLibraryModels'):t('noLibraryTextures') }}</p></template></div></div></div>
</template>

<style scoped>
.train-editor{--e-bg:var(--studio-bg,#141517);--e-surface:var(--studio-surface,#1b1c1f);--e-raised:var(--studio-raised,#232428);--e-border:var(--studio-border,#303136);--e-text:var(--studio-text,#e8e8ec);--e-muted:var(--studio-muted,#a4a5ad);--e-quiet:var(--studio-quiet,#73757e);--e-hover:var(--studio-hover,#28292e);--e-selected:var(--studio-selected,#33343a);position:relative;display:flex;flex-direction:column;min-width:0;min-height:0;height:100%;margin:0;padding:0;border:0;overflow:hidden;background:var(--e-bg);color:var(--e-text);font:12px var(--studio-font,'Segoe UI Variable','Segoe UI',sans-serif)}
.editor-load-strip{position:absolute;z-index:6;top:48px;left:50%;width:min(360px,80%);padding:9px 14px;transform:translateX(-50%);border:1px solid var(--e-border);border-radius:0 0 7px 7px;background:#252a30ed;pointer-events:none}.editor-load-strip :deep(.loading-progress){width:100%}
.viewport-loading{position:absolute;z-index:4;inset:0;display:grid;place-items:center;background:#191b1feb;pointer-events:none}
.editor-busy-progress{position:absolute;z-index:8;inset:0;display:grid;place-items:center;background:#191b1fd9}
.asset-picker-scrim{position:fixed;z-index:1000;inset:0;display:grid;place-items:center;background:#0009}.asset-picker{width:min(440px,90vw);max-height:75vh;display:flex;flex-direction:column;padding:18px;border:1px solid #59636e;border-radius:8px;background:#252a30;color:#edf1f5;box-shadow:0 18px 48px #0008}.asset-picker header{display:flex;align-items:center;justify-content:space-between}.asset-picker h2{font-size:18px;margin:0 0 15px}.asset-picker button{cursor:pointer}.asset-picker header button{border:0;background:none;color:#b6c0cb}.asset-picker label{display:flex;align-items:center;gap:8px;border:1px solid #59636e;border-radius:5px;padding:8px}.asset-picker input{border:0;outline:0;background:none;color:inherit;flex:1}.asset-picker-items{overflow:auto;display:grid;gap:7px;margin-top:12px}.asset-picker-items button{display:flex;align-items:center;gap:12px;text-align:left;padding:10px;border:1px solid #46505a;border-radius:5px;background:#30363d;color:inherit}.asset-picker-items button:hover{border-color:#cedbe9}.asset-picker-items span{display:grid;gap:3px}.asset-picker-items small,.asset-picker-items p{color:#aeb9c5}
.train-editor button,.train-editor input,.train-editor select,.train-editor textarea{font-family:inherit;box-sizing:border-box}
.train-editor button{cursor:pointer;transition:background .12s,color .12s}.train-editor button:disabled{opacity:.32;cursor:default}
.train-editor button:focus-visible,.train-editor input:focus-visible,.train-editor select:focus-visible,.train-editor textarea:focus-visible{outline:1px solid #b8bac3;outline-offset:1px}.train-editor:disabled .editor-body{opacity:.65}
.editor-toolbar{height:40px;flex:none;display:flex;align-items:center;gap:10px;padding:0 12px;border-bottom:1px solid var(--e-border);background:var(--e-surface)}
.tool-group{display:flex;align-items:center;gap:2px;padding-right:10px;border-right:1px solid var(--e-border);flex:none}
.tool-group button{height:28px;display:flex;align-items:center;gap:6px;padding:0 8px;border:0;border-radius:4px;background:transparent;color:var(--e-muted);font-size:12px;white-space:nowrap}
.tool-group button:hover:not(:disabled),.tool-group button.active{background:var(--e-hover);color:var(--e-text)}.tool-group svg,.editor-export svg{width:15px;height:15px;stroke-width:1.65}.tool-spacer{flex:1;min-width:0}
.camera-picker{height:28px;display:flex;align-items:center;gap:6px;padding:0 6px;color:var(--e-muted)}
.camera-picker select{min-width:0;max-width:116px;border:0;outline:0;background:var(--e-surface);color:var(--e-text);font-size:12px;padding:3px 2px}
.editor-export{height:28px;display:flex;align-items:center;gap:7px;flex:none;padding:0 11px;border:1px solid #d8d9df;border-radius:4px;background:#e4e5e9;color:#202126;font-size:12px;font-weight:600;white-space:nowrap}.editor-export:hover{background:#f4f4f6}
.editor-body{flex:1;display:grid;grid-template-columns:220px minmax(280px,1fr) 310px;min-height:0;padding-bottom:25px}
.carriage-panel{display:flex;flex-direction:column;min-height:0;padding:0 8px 8px;border-right:1px solid var(--e-border);background:var(--e-surface)}
.train-identity{height:64px;flex:none;display:flex;align-items:center;gap:9px;padding:10px 3px;border-bottom:1px solid var(--e-border);margin-bottom:12px}
.train-thumbnail{width:54px;height:40px;flex:none;overflow:hidden;border-radius:4px;background:var(--e-raised)}.train-thumbnail img,.carriage-preview img{width:100%;height:100%;object-fit:contain}
.train-identity>div:last-child{min-width:0;flex:1}.train-identity strong,.train-identity span{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.train-identity strong{font-size:12px;font-weight:600;line-height:1.4}.train-identity span{margin-top:4px;color:var(--e-quiet);font-size:10px}
.carriage-search,.tree-search{height:30px;flex:none;display:flex;align-items:center;gap:7px;padding:0 8px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-bg);color:var(--e-quiet)}
.carriage-search input,.tree-search input{width:100%;min-width:0;padding:0;border:0;outline:0;background:transparent;color:var(--e-text);font-size:12px}.carriage-search input::placeholder,.tree-search input::placeholder{color:var(--e-quiet)}
.panel-heading{height:42px;flex:none;display:flex;align-items:center;justify-content:space-between;padding:0 3px}.panel-heading strong{font-size:12px;font-weight:600;color:var(--e-muted)}
.panel-heading button{display:flex;align-items:center;gap:4px;padding:4px 5px;border:0;border-radius:4px;background:transparent;color:var(--e-muted);font-size:10px}.panel-heading button:hover{background:var(--e-hover);color:var(--e-text)}
.carriage-cards{display:flex;flex-direction:column;gap:4px;flex:1;min-height:0;overflow:auto}
.carriage-order-move,.consist-order-move{transition:transform 200ms var(--motion-ease,ease)}
.carriage-order-enter-active,.carriage-order-leave-active,.consist-order-enter-active,.consist-order-leave-active{transition:opacity 150ms ease,transform 150ms var(--motion-ease,ease)}
.carriage-order-enter-from,.carriage-order-leave-to,.consist-order-enter-from,.consist-order-leave-to{opacity:0;transform:translateY(4px)}
.carriage-card{width:100%;height:72px;min-height:72px;display:flex;align-items:center;gap:9px;padding:8px;border:1px solid transparent;border-radius:5px;background:transparent;color:var(--e-text);text-align:left}.carriage-card:hover{background:var(--e-hover)}
.carriage-card.active{background:var(--e-selected);border-color:#44454d;box-shadow:inset 2px 0 0 #c0c2cb}.carriage-preview{width:72px;height:46px;flex:none;overflow:hidden;border-radius:3px;background:var(--e-bg)}
.carriage-copy{flex:1;min-width:0}.carriage-copy strong,.carriage-copy small{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.carriage-copy strong{font-size:12px;font-weight:500;line-height:1.5}.carriage-copy small{margin-top:4px;font-size:9px;color:var(--e-quiet)}.carriage-card.active .carriage-copy small{color:var(--e-muted)}.carriage-number{align-self:flex-start;margin-top:2px;color:var(--e-quiet);font-size:9px}
.carriage-actions{display:grid;grid-template-columns:28px 28px 1fr 1fr;gap:3px;flex:none;margin-top:8px;padding-top:8px;border-top:1px solid var(--e-border)}
.carriage-actions button{height:29px;display:flex;align-items:center;justify-content:center;gap:4px;padding:0 3px;border:0;border-radius:4px;background:transparent;color:var(--e-muted);font-size:9px}.carriage-actions svg{width:14px;height:14px;flex:none}.carriage-actions button:hover:not(:disabled){background:var(--e-hover);color:var(--e-text)}
.editor-center{min-width:0;min-height:0;display:grid;grid-template-rows:minmax(200px,1.86fr) minmax(155px,1fr);background:var(--e-bg)}.editor-center.with-consist{grid-template-rows:minmax(190px,1.86fr) 82px minmax(145px,1fr)}
.viewport-panel{position:relative;min-width:0;min-height:0;border-bottom:1px solid var(--e-border)}
.editor-mode{position:absolute;z-index:2;top:10px;left:12px;min-height:29px;padding:0 8px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-surface);color:var(--e-text);font:inherit;font-size:12px;cursor:pointer}.editor-mode:hover,.editor-mode:focus-visible{border-color:var(--e-muted)}
.model-warning{position:absolute;left:12px;right:12px;bottom:10px;display:flex;align-items:flex-start;gap:7px;padding:7px 9px;border:1px solid #665a42;border-radius:4px;background:#302b23ef;color:#cfba91;font-size:10px;line-height:1.5}.model-warning svg,.inline-warning svg,.compat-note svg{flex:none;margin-top:1px}
.environment-caption{position:absolute;right:12px;bottom:10px;padding:5px 8px;border-radius:3px;background:#1b1c1fcc;color:#d0d1d6;font-size:10px}.environment-caption.with-warning{bottom:65px}
.hierarchy-panel{display:flex;flex-direction:column;min-height:0;background:var(--e-surface)}.hierarchy-tabs{height:35px;flex:none;display:flex;align-items:stretch;padding:0 10px;border-bottom:1px solid var(--e-border)}
.hierarchy-tabs button{border:0;border-bottom:1px solid transparent;background:transparent;color:var(--e-quiet);padding:0 11px;font-size:12px}.hierarchy-tabs button.active{color:var(--e-text);border-bottom-color:#c2c4cb}.hierarchy-tabs button:hover{color:var(--e-text)}.hierarchy-tabs button:first-child{order:2;margin-left:auto;font-size:10px}.tree-search{height:28px;margin:8px 10px 6px}
.materials-list{min-height:0;overflow:auto;padding:0 10px 8px}.material-row{display:flex;align-items:center;gap:9px;padding:8px 3px;border-bottom:1px solid var(--e-border);color:var(--e-text)}.material-row>span:nth-child(2){flex:1;min-width:0}.material-row strong,.material-row small{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.material-row strong{font-size:12px;font-weight:500}.material-row small{font-size:10px;color:var(--e-quiet);margin-top:4px}.material-swatch{width:24px;height:24px;flex:none;border:1px solid var(--e-border);border-radius:3px}
.material-row button,.layer-actions button{display:flex;align-items:center;justify-content:center;gap:4px;flex:none;min-height:27px;padding:0 7px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-raised);color:var(--e-muted);font-size:10px}.material-row button:hover,.layer-actions button:hover{background:var(--e-hover);color:var(--e-text)}.tree-empty{display:grid;place-items:center;min-height:90px;color:var(--e-quiet);font-size:12px}
.consist-panel{min-width:0;overflow:hidden;padding:7px 10px;border-bottom:1px solid var(--e-border);background:var(--e-surface)}.consist-heading{display:flex;align-items:center;gap:4px;font-size:10px}.consist-heading select{max-width:128px;border:0;background:var(--e-surface);color:var(--e-text);font:inherit;padding:3px}
.consist-heading button{height:25px;display:flex;align-items:center;gap:4px;padding:0 5px;border:0;border-radius:3px;background:transparent;color:var(--e-muted);font-size:10px;white-space:nowrap}.consist-heading button:hover,.consist-heading button.active{background:var(--e-hover);color:var(--e-text)}.consist-items{display:flex;align-items:center;gap:5px;overflow-x:auto;margin-top:5px}.consist-items button{display:flex;align-items:center;gap:8px;white-space:nowrap;padding:6px 8px;border:1px solid var(--e-border);border-radius:3px;background:var(--e-raised);color:var(--e-muted);font-size:10px}.consist-items button.active{border-color:#777983;background:var(--e-selected);color:var(--e-text)}.consist-items button span,.consist-items small{color:var(--e-quiet)}
@media(prefers-reduced-motion:reduce){.carriage-order-move,.consist-order-move,.carriage-order-enter-active,.carriage-order-leave-active,.consist-order-enter-active,.consist-order-leave-active{transition:none!important}}
.editor-status{position:absolute;left:0;right:0;bottom:0;height:25px;display:flex;align-items:center;gap:9px;padding:0 12px;border-top:1px solid var(--e-border);background:var(--e-surface);color:var(--e-quiet);font-size:10px}.editor-status i{width:2px;height:2px;border-radius:50%;background:var(--e-quiet)}.status-back{display:flex;align-items:center;gap:5px;margin-left:auto;padding:2px 6px;border:0;border-radius:3px;background:transparent;color:var(--e-muted);font-size:10px}.status-back:hover{background:var(--e-hover)}.status-right{display:flex;align-items:center;gap:5px;margin-left:8px}
.inspector{display:grid;grid-template-rows:minmax(120px,min(var(--scene-panel-height),calc(100% - 140px))) 8px minmax(132px,1fr);min-height:0;overflow:hidden;border-left:1px solid var(--e-border);background:var(--e-surface)}.scene-panel,.inspector-properties{display:flex;flex-direction:column;min-height:0;overflow:hidden}.scene-panel-title{height:38px;flex:none;display:flex;align-items:center;padding:0 13px;border-bottom:1px solid var(--e-border);color:var(--e-text);font-size:12px;font-weight:600}.scene-panel-content{min-height:0;overflow:auto}.inspector-splitter{display:grid;place-items:center;touch-action:none;cursor:row-resize;background:var(--e-bg);border-top:1px solid var(--e-border);border-bottom:1px solid var(--e-border)}.inspector-splitter:hover,.inspector-splitter:focus-visible{background:var(--e-hover);outline:none}.inspector-splitter span{width:34px;height:2px;border-radius:3px;background:var(--e-quiet)}.inspector-splitter:hover span,.inspector-splitter:focus-visible span{background:var(--e-text)}.inspector-tabs{height:38px;flex:none;display:grid;grid-template-columns:repeat(4,1fr);padding:0 6px;border-bottom:1px solid var(--e-border)}
.inspector-tabs button{border:0;border-bottom:1px solid transparent;background:transparent;color:var(--e-quiet);font-size:12px}.inspector-tabs button.active{color:var(--e-text);border-bottom-color:#c2c4cb}.inspector-tabs button:hover{color:var(--e-text)}.inspector-content{min-height:0;overflow:auto;padding:0 13px 14px}
.inspector-section,.model-card{padding:16px 0;margin:0;border:0;border-bottom:1px solid var(--e-border);background:none}.inspector-section:last-child,.model-card:last-child{border-bottom:0}.inspector h2{margin:0 0 14px;font:600 12px var(--studio-font,'Segoe UI Variable','Segoe UI',sans-serif);color:var(--e-text)}
.inspector label{display:grid;grid-template-columns:95px minmax(0,1fr);align-items:center;gap:7px;margin:0 0 9px;color:var(--e-muted);font-size:12px;line-height:1.4}
.inspector input,.inspector textarea,.inspector select{width:100%;min-width:0;min-height:32px;padding:6px 8px;border:1px solid var(--e-border);border-radius:4px;outline:0;background:var(--e-bg);color:var(--e-text);font-size:12px;line-height:1.4}.inspector input:hover,.inspector select:hover{border-color:#45464e}.inspector input[readonly]{color:var(--e-muted)}.inspector .color-field{grid-template-columns:95px 32px minmax(0,1fr)}.inspector input[type=color]{width:32px;height:28px;min-height:28px;padding:3px;cursor:pointer}.color-value{font-size:10px;color:var(--e-quiet);font-variant-numeric:tabular-nums}.inspector textarea{min-height:72px;resize:vertical}.inspector label:has(textarea){align-items:start}
.model-offset{min-inline-size:0;margin:14px 0;padding:0;border:0}
.model-offset legend{padding:0;font-size:12px;color:var(--e-muted)}
.model-offset .field-grid{grid-template-columns:repeat(3,minmax(0,1fr));margin:6px 0 0}
.field-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:11px 12px;margin:14px 0}.inspector .field-grid label{display:flex;flex-direction:column;align-items:stretch;gap:6px;margin:0;font-size:10px;color:var(--e-muted)}
.model-card-head{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:12px}.model-card-head h2{margin:0}.model-card-head button{display:flex;align-items:center;gap:5px;padding:4px 5px;border:0;border-radius:3px;background:transparent;color:var(--e-muted);font-size:10px}.model-card-head button:hover{background:var(--e-hover);color:var(--e-text)}
.empty-slot{height:58px;display:flex;align-items:center;justify-content:center;gap:8px;border:1px dashed var(--e-border);border-radius:4px;color:var(--e-quiet);font-size:10px}.model-layer-card{padding:10px 0 0;margin-top:10px;border-top:1px solid var(--e-border)}.model-layer-card:first-of-type{margin-top:0}
.layer-title{display:flex;align-items:center;gap:7px;margin-bottom:10px;color:var(--e-quiet)}.layer-title>button{display:grid;place-items:center;flex:none;width:24px;height:28px;padding:0;border:0;border-radius:3px;background:transparent;color:var(--e-muted)}.layer-title>button:hover{background:var(--e-hover)}.layer-title>span{flex:1;min-width:0}.layer-title input{height:28px;min-height:28px;padding:3px 5px;border-color:transparent;background:transparent;font-size:12px;font-weight:500}.layer-title input:hover,.layer-title input:focus{border-color:var(--e-border);background:var(--e-bg)}.layer-title small{display:block;padding-left:5px;margin-top:2px;font-size:9px;color:var(--e-quiet)}.model-layer-card.active .layer-title{color:var(--e-text)}.model-layer-card.active .layer-title>span{box-shadow:inset 2px 0 0 #a8aab3}
.inspector .switch-row{min-height:34px;display:flex;align-items:center;justify-content:space-between;gap:10px;margin:0;border:0}.switch-row span{display:flex;align-items:center;gap:7px}.inspector .switch-row input[type=checkbox]{appearance:none;position:relative;flex:none;width:29px;min-height:16px;height:16px;padding:0;border:1px solid #4b4d55;border-radius:9px;background:#303138;cursor:pointer}.switch-row input[type=checkbox]:before{content:'';position:absolute;left:2px;top:2px;width:10px;height:10px;border-radius:50%;background:#858791;transition:transform .12s}.inspector .switch-row input[type=checkbox]:checked{border-color:#c1c3cb;background:#bfc1ca}.switch-row input[type=checkbox]:checked:before{transform:translateX(13px);background:#303138}
.inspector .model-file{margin-top:8px;font-size:10px}.layer-actions{display:flex;justify-content:space-between;gap:7px;padding:6px 0 10px}.binding-row{width:100%;min-height:33px;display:flex;align-items:center;justify-content:space-between;gap:8px;padding:0;border:0;border-top:1px solid var(--e-border);background:none;color:var(--e-muted);font-size:10px;text-align:left}.binding-row:hover{color:var(--e-text)}.binding-row span:last-child{display:flex;align-items:center;gap:3px;color:var(--e-quiet)}
.inline-warning,.compat-note{display:flex;align-items:flex-start;gap:7px;margin-top:8px;padding:8px;border-radius:3px;background:#302b23;color:#c7b48c;font-size:10px;line-height:1.5}.inspector-hint{margin:0 0 12px;color:var(--e-quiet);font-size:12px;line-height:1.6}.editor-loading{height:400px;display:grid;place-items:center;color:var(--studio-muted,#a4a5ad);font:12px var(--studio-font,'Segoe UI Variable','Segoe UI',sans-serif)}
@media(min-width:1600px){.editor-body{grid-template-columns:220px minmax(280px,1fr) 320px}}
@media(max-width:1180px){.editor-toolbar{gap:7px}.tool-group{padding-right:7px}.tool-group button span{display:none}.editor-body{grid-template-columns:210px minmax(260px,1fr) 300px}.carriage-actions button span{display:none}}
@media(max-width:950px){.editor-body{grid-template-columns:190px minmax(250px,1fr) 280px}.editor-toolbar{padding:0 8px;gap:5px}.tool-group button{padding:0 5px}.camera-picker{max-width:112px}.camera-picker select{max-width:84px}.carriage-card{gap:7px;padding:7px 5px}.carriage-preview{width:64px}.inspector-content{padding:0 10px 12px}.inspector label{grid-template-columns:85px minmax(0,1fr)}.inspector .color-field{grid-template-columns:85px 32px minmax(0,1fr)}.consist-heading button{font-size:9px}.consist-heading select{max-width:108px}}
</style>
