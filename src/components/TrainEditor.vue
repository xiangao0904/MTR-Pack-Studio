<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { AlertTriangle, ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Box, BoxSelect, ChevronDown, ChevronRight, Copy, Eye, EyeOff, FileBox, Grid3X3, Link2, Maximize, Plus, RotateCcw, Search, Trash2, Upload, Undo2, Redo2, TrainTrack } from '@lucide/vue'
import { toPreviewLayer } from '../lib/preview-layer'
import EditorWorkspace from './EditorWorkspace.vue'
import LoadingProgress from './LoadingProgress.vue'
const ModelViewport = defineAsyncComponent(() => import('./ModelViewport.vue'))
import MaterialEditor from './MaterialEditor.vue'
import type { MaterialProperties, RenderStage, TextureChannel } from '../lib/projects'
import ModelHierarchy from './ModelHierarchy.vue'
import { partSelectionIds, setModelVisibility, type VisibilityTarget } from '../lib/model-tree'
import ViewportModeControls from './ViewportModeControls.vue'
import SceneSettingsPanel from './SceneSettingsPanel.vue'
import DoorPreviewPanel from './DoorPreviewPanel.vue'
import type { DoorAnimation, DoorPreviewOffset, DoorPreviewTarget } from '../lib/door-preview'
import { loadViewportPreferences, type PreviewRenderMode } from '../lib/viewport-settings'
import { trainHistorySnapshot } from '../lib/editor-history'
import { useEditorSession, useModelSelection } from '../lib/editor-session'
import { t } from '../i18n'
import {
  attachModelAsset, deleteAsset, getImageAsset, getLegacyTrainSlots, getModelAsset,
  getProject, getRail, getTrain, importModel, inTauri, listAssets, storeImageBytes, updateTrain,
  type AssetDefinition, type CarPlacementRule, type CarriageDefinition, type ContentEntry,
  type LegacyTrainPreviewRequest, type LegacyTrainSlot, type ModelLayer, type RailDefinition,
  type TrainDefinition, type ValidationIssue,
} from '../lib/projects'
import Mtr4PartEditor from './Mtr4PartEditor.vue'
import InterCarModelEditor from './InterCarModelEditor.vue'
import { editPartBehaviors, newInterCarModel, type Mtr4Part } from '../lib/mtr4-vehicle'
import { chooseModelImport, chooseTextureImport, useAssetChoices } from '../lib/asset-workflow'
import { setMaterialTexture } from '../lib/model-material'
import { arrangeConsist, arrangeLegacyConsist, matchesPlacement } from '../lib/train-preview'
import { carriageThumbnailSignature } from '../lib/thumbnail-signature'
import { moveConsistItem, nearestConsistSlot } from '../lib/consist-order'
import { isBuiltInRailId } from '../lib/rail-preview-options'

const props = defineProps<{ projectPath: string; entry: ContentEntry }>()
const emit = defineEmits<{ back: []; export: []; changed: [entry: ContentEntry]; status: [value: 'saving' | 'saved' | 'failed']; error: [message: string]; ready: [] }>()
type Tab = 'general' | 'models' | 'placement'
const editorMode = ref<'model' | 'animation'>('model')
const doorOffsets = ref<DoorPreviewOffset[]>([])
const train = ref<TrainDefinition>()
const selectedCarriageId = ref('')
const { selectedLayerId, selectedPartId, selectedInstanceKey, selectModel } = useModelSelection()
const picker = ref<{kind:'model';slot:'body'|'bogie1'|'bogie2';replace?:ModelLayer}|{kind:'texture';materialId:string;channel?:TextureChannel}>()
const { models: modelChoices, textures: textureChoices, loading: catalogLoading, load: loadAssetChoices } = useAssetChoices(() => props.projectPath)
const assetQuery = ref('')
const pickerItems = computed(() => (picker.value?.kind==='model' ? modelChoices.value : textureChoices.value).filter(item=>item.name.toLowerCase().includes(assetQuery.value.toLowerCase())))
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
const footprintPreference = 'mtr-pack-studio:show-carriage-footprint'
const showCarriageFootprint = ref(localStorage.getItem(footprintPreference) !== 'false')
watch(showCarriageFootprint, value => localStorage.setItem(footprintPreference, String(value)))
const specialPartsPreference = 'mtr-pack-studio:show-special-parts'
const showSpecialParts = ref(localStorage.getItem(specialPartsPreference) !== 'false')
watch(showSpecialParts, value => localStorage.setItem(specialPartsPreference, String(value)))
const renderStages: { value: RenderStage; label: ReturnType<typeof t> }[] = [
  {value:'EXTERIOR',label:t('stageExterior')}, {value:'EXTERIOR_TRANSLUCENT',label:t('stageExteriorTranslucent')},
  {value:'INTERIOR',label:t('stageInterior')},
  {value:'INTERIOR_TRANSLUCENT',label:t('stageInteriorTranslucent')}, {value:'LIGHT',label:t('stageLight')},
  {value:'ALWAYS_ON_LIGHT',label:t('stageAlwaysOnLight')},
]
const storedRenderMode = localStorage.getItem('mtr-pack-studio:render-mode')
const renderMode = ref<PreviewRenderMode>(storedRenderMode === 'unlit' ? 'material' : storedRenderMode === 'material' || storedRenderMode === 'minecraft' ? storedRenderMode : 'studio')
watch(renderMode, value => localStorage.setItem('mtr-pack-studio:render-mode', value))
const viewportSettings = ref(loadViewportPreferences())
watch(viewportSettings, value => localStorage.setItem('mtr-pack-studio:viewport-settings', JSON.stringify(value)), {deep:true})
const workspace = ref<InstanceType<typeof EditorWorkspace>>()
const inspector = computed(() => workspace.value?.inspector)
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
const treeTab = ref<'consist' | 'model' | 'materials'>('model')
function loadViewFlags() {
  try { const saved = JSON.parse(localStorage.getItem('mtr-pack-studio:view-flags') || '{}'); return Object.fromEntries((['studio','material','minecraft'] as const).map(mode=>[mode,{grid:typeof saved?.[mode]?.grid==='boolean'?saved[mode].grid:mode==='studio',wireframe:saved?.[mode]?.wireframe===true}])) as Record<PreviewRenderMode,{grid:boolean;wireframe:boolean}> } catch { return {studio:{grid:true,wireframe:false},material:{grid:false,wireframe:false},minecraft:{grid:false,wireframe:false}} }
}
const viewFlags = ref(loadViewFlags())
watch(viewFlags, value=>localStorage.setItem('mtr-pack-studio:view-flags',JSON.stringify(value)),{deep:true})
const showGrid = computed({get:()=>viewFlags.value[renderMode.value].grid,set:value=>{viewFlags.value[renderMode.value].grid=value}})
const wireframe = computed({get:()=>viewFlags.value[renderMode.value].wireframe,set:value=>{viewFlags.value[renderMode.value].wireframe=value}})
const viewMode = ref<'single'|'consist'>('single')
const consistProfile = ref<'recommended' | 'mtr3'>('recommended')
const legacyPreview = computed(() => consistProfile.value === 'mtr3')
const legacyCount = ref<number>()
const defaultLegacyCount = computed(() => Math.max(1, Math.min(64, train.value?.previewConsist.length || 1)))
const legacySlotIndex = ref(0)
const selectedInstance = ref(0)
const isWholeTrain = computed(() => viewMode.value === 'consist')
const dragIndex = ref<number>()
const dropIndex = ref<number>()
const reordering = ref(false)
type ConsistDrag = { pointerId: number; from: number; startX: number; startY: number; x: number; y: number; active: boolean }
let consistDrag: ConsistDrag | undefined
let autoScrollFrame = 0
let suppressClick = false
let suppressClickAt = 0
const consistKeys = new WeakMap<object, number>()
let nextConsistKey = 0
function consistKey(instance: object) { let key = consistKeys.get(instance); if (!key) { key = ++nextConsistKey; consistKeys.set(instance, key) } return key }
const thumbnails = ref<Record<string,string>>({})
const viewport = ref<{ fitView: (includeGuides?: boolean) => void; panToCarriage: (z: number, length: number, width: number, closeUp: boolean) => void }>()
let frameOnReady = false
const editorRoot = ref<HTMLElement>()
let alive = true
let operationPromise: Promise<void> | undefined
const thumbnailJobs = new Map<string, Promise<void>>()
const session = useEditorSession(train, {
  save: snapshot => updateTrain(props.projectPath, snapshot, snapshot.revision),
  changed: saved => emit('changed', { ...props.entry, name: saved.name, updatedAt: Date.now() }),
  status: status => emit('status', status),
  error: cause => emit('error', message(cause)),
  blocked: () => importing.value || loading.value,
  normalize: trainHistorySnapshot,
  operation: () => operationPromise,
  beforeSave: () => Promise.all([...thumbnailJobs.values()]),
  prepareRestore: restoreThumbnails,
  afterRestore: async () => {
    if (!train.value?.carriages.some(car => car.id === selectedCarriageId.value)) {
      selectedCarriageId.value = train.value?.carriages[0]?.id ?? ''
    }
    if (!legacyPreview.value && isWholeTrain.value) restoreConsistSelection()
    if (!layers.value.some(layer => layer.id === selectedLayerId.value)) clearSelection()
    await loadAssets()
  },
})
const { canUndo, canRedo, flush, flushEdits, travelHistory } = session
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

const layers = computed(() => carriage.value ? [...carriage.value.bodyModels, ...carriage.value.bogie1Models, ...carriage.value.bogie2Models] : [])
const selectedLayer = computed(() => layers.value.find(item => item.id === selectedLayerId.value))
const selectedAsset = computed(() => selectedLayer.value ? assets.value[selectedLayer.value.assetId] : undefined)
const selectedPartIds = computed(() => partSelectionIds(selectedAsset.value?.parts, selectedPartId.value, selectedAsset.value?.sourceFormat))
const behaviorObject = computed(() => {
  const ids = selectedPartIds.value
  const part = selectedAsset.value?.parts.find(part => part.id === ids[0])
  if (!part) return
  const behaviors = ids.map(id => selectedLayer.value?.mtr4Parts?.[id])
  return {
    name: part.name,
    behavior: behaviors[0],
    mixedKind: new Set(behaviors.map(value => value?.kind ?? 'NORMAL')).size > 1,
    mixedCondition: new Set(behaviors.map(value => value?.condition ?? 'NORMAL')).size > 1,
    configured: behaviors.some(Boolean),
  }
})
function updatePartBehavior(patch?: Mtr4Part) {
  const layer = selectedLayer.value
  if (!layer || !behaviorObject.value) return
  layer.mtr4Parts = editPartBehaviors(layer.mtr4Parts, selectedPartIds.value, patch)
}
const interCarTypes = [
  { key: 'gangway', label: 'gangwayModel' }, { key: 'barrier', label: 'barrierModel' },
] as const
async function importInterCarTexture(key: typeof interCarTypes[number]['key'], index: number) {
  const layer = selectedLayer.value
  if (!layer || importing.value) return
  importing.value = true
  try {
    const hash = await chooseTextureImport(flushEdits)
    const model = layer[key]
    if (hash && model) {
      model.textures[index] = hash
      await flushEdits()
      await loadAssetChoices('texture')
    }
  } catch (cause) { session.report(cause) }
  finally { importing.value = false }
}
const selectedDoorTarget = computed<DoorPreviewTarget | undefined>(() => {
  const layer = selectedLayer.value
  const part = selectedAsset.value?.parts.find(item => item.id === selectedPartId.value)
  if (!layer || !part) return
  return { layerId: layer.id, assetId: layer.assetId, partIds: selectedPartIds.value, name: part.name }
})
function editDoorAnimation(target: DoorPreviewTarget, changes: Partial<DoorAnimation> | null) {
  const layer = carriage.value?.bodyModels.find(layer => layer.id === target.layerId && layer.assetId === target.assetId)
  if (!layer || !target.partIds.length) return
  perform(() => {
    const animations = { ...layer.doorAnimations }
    const defaults: DoorAnimation = { side: 'left', preset: 'standard', outward: 0.06, longitudinal: 0.7, mtr3Enabled: false }
    for (const id of target.partIds) {
      if (changes === null) delete animations[id]
      else animations[id] = { ...(animations[id] ?? defaults), ...changes }
    }
    layer.doorAnimations = Object.keys(animations).length ? animations : undefined
  })
}
const thumbnailModelSignature = computed(() => carriage.value && layers.value.length && layers.value.every(layer => !!assets.value[layer.assetId]) ? carriageThumbnailSignature(carriage.value,assets.value) : undefined)
const hasModels = (car:CarriageDefinition) => !!(car.bodyModels.length+car.bogie1Models.length+car.bogie2Models.length)
const recommendedInstances = computed(() => train.value ? arrangeConsist(train.value) : [])
const recommendedSelection = computed(() => recommendedInstances.value.find(item => item.index === selectedInstance.value))
const nativePreview = inTauri()
const nativeLegacySlots = shallowRef<LegacyTrainSlot[]>([])
const legacyPreviewRequest = computed<LegacyTrainPreviewRequest | undefined>(() => {
  const cars = train.value?.carriages
  const first = cars?.[0]
  if (!nativePreview || !legacyPreview.value || !cars || !first || !Number.isFinite(first.length)) return
  const assetParts: Record<string, string[]> = Object.create(null)
  const carriages = cars.map(car => ({
    id: car.id,
    placement: car.placement,
    layers: [...car.bodyModels, ...car.bogie1Models, ...car.bogie2Models].map(({ id, assetId, partRules }) => {
      assetParts[assetId] ??= assets.value[assetId]?.parts.map(part => part.id) ?? []
      return { id, assetId, partRules }
    }),
  }))
  return { length: first.length, count: legacyCount.value ?? defaultLegacyCount.value, carriages, assetParts }
})
let pendingLegacyPreview: Promise<void> | undefined
watch(legacyPreviewRequest, (request, _, onCleanup) => {
  if (!request) {
    nativeLegacySlots.value = []
    pendingLegacyPreview = undefined
    return
  }
  let current = true
  onCleanup(() => { current = false })
  pendingLegacyPreview = getLegacyTrainSlots(request).then(slots => {
    if (current) nativeLegacySlots.value = slots
  }).catch(cause => {
    if (current) emit('error', message(cause))
  })
}, { deep: true })

const legacySlots = computed(() => {
  const cars = train.value?.carriages ?? []
  const first = cars[0]
  if (!first) return []
  if (nativePreview) {
    const byId = new Map(cars.map(car => [car.id, car]))
    return nativeLegacySlots.value.map(slot => ({
      index: slot.index, z: slot.z, length: first.length, width: first.width,
      carriages: slot.carriages.flatMap(instance => {
        const car = byId.get(instance.id)
        return car ? [car] : []
      }),
      hiddenByCarriage: new Map(slot.carriages.map(instance => [instance.id, instance.hiddenByLayer])),
    }))
  }
  const count = legacyCount.value ?? defaultLegacyCount.value
  const rules = cars.map(car => {
    const partRules = [...car.bodyModels, ...car.bogie1Models, ...car.bogie2Models].flatMap(layer =>
      assets.value[layer.assetId]?.parts.map(part => layer.partRules[part.id] ?? car.placement) ?? [])
    return { carriage: car, rules: partRules.length ? partRules : [car.placement] }
  })
  return arrangeLegacyConsist(first, count, rules).map(slot => ({ ...slot, hiddenByCarriage: undefined }))
})
const activeLegacySlot = computed(() => legacySlots.value[legacySlotIndex.value] ?? legacySlots.value[0])
const shownLegacySlots = computed(() => isWholeTrain.value ? legacySlots.value : activeLegacySlot.value ? [activeLegacySlot.value] : [])
const previewInstances = computed<{
  carriage: CarriageDefinition
  index: number
  z: number
  reversed: boolean
  hiddenByLayer?: Record<string, string[]>
}[]>(() => {
  if (legacyPreview.value) return shownLegacySlots.value.flatMap(slot => slot.carriages.map(car => ({
    carriage: car, index: slot.index, z: isWholeTrain.value ? slot.z : 0, reversed: false,
    hiddenByLayer: slot.hiddenByCarriage?.get(car.id),
  })))
  if (isWholeTrain.value) return recommendedInstances.value
  return carriage.value ? [{ carriage: carriage.value, index: 0, z: 0, reversed: false }] : []
})
const viewportAssets = computed(() => previewInstances.value.flatMap(instance => {
  const car = instance.carriage
  const count = legacySlots.value.length
  const position = instance.index + 1
  const groups = [
    { models: car.bodyModels, offset: 0 },
    { models: car.bogie1Models, offset: car.bogie1Position },
    { models: car.bogie2Models, offset: car.bogie2Position },
  ]
  return groups.flatMap(group => group.models.map(layer => {
    const asset = assets.value[layer.assetId]
    const hiddenByPlacement = nativePreview
      ? instance.hiddenByLayer?.[layer.id]
      : legacyPreview.value
        ? asset?.parts.filter(part => !matchesPlacement(layer.partRules[part.id] || car.placement, position, count)).map(part => part.id)
        : undefined
    const preview = toPreviewLayer(layer, {
      key: `${instance.index}:${layer.id}`,
      carriageId: car.id,
      z: instance.z,
      reversed: instance.reversed,
      bogieOffset: group.offset,
      hiddenByPlacement,
    }, asset)
    return {
      ...preview,
      modelOffset: car.modelOffset,
      specialParts: legacyPreview.value ? undefined : layer.mtr4Parts,
      nativePartModel: asset?.sourceFormat === 'bbmodel',
    }
  }))
}))
const viewportGuides = computed(() => legacyPreview.value
  ? shownLegacySlots.value.map(slot => ({ key: `mtr3:${slot.index}`, length: slot.length, width: slot.width, z: isWholeTrain.value ? slot.z : 0, reversed: false }))
  : previewInstances.value.map(item => ({ key: `${item.index}:${item.carriage.id}`, length: item.carriage.length, width: item.carriage.width, z: item.z, reversed: item.reversed })))
const viewportSelectedInstance = computed(() => {
  if (selectedInstanceKey.value) return selectedInstanceKey.value
  if (!selectedLayerId.value) return undefined
  const index = legacyPreview.value ? activeLegacySlot.value?.index : isWholeTrain.value ? recommendedSelection.value?.index : 0
  return index === undefined ? undefined : `${index}:${selectedLayerId.value}`
})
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
    const loaded = await getTrain(props.projectPath, props.entry.id)
    session.reset(loaded);selectedCarriageId.value=loaded.carriages[0]?.id||''
    loading.value=false;void loadResources();await nextTick();emit('status','saved');emit('ready')
    requestAnimationFrame(()=>{if(alive)mountViewport.value=true})
  } catch(cause){loadFailed.value=true;emit('error',message(cause));emit('status','failed')}
  finally{loading.value=false}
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
watch(selectedCarriageId,clearSelection,{flush:'sync'})
onMounted(()=>{void load();window.addEventListener('keydown',editorShortcut)})
onBeforeUnmount(()=>{finishConsistDrag();alive=false;window.removeEventListener('keydown',editorShortcut);Object.values(thumbnails.value).forEach(url=>URL.revokeObjectURL(url))})
async function immediate(action:()=>void){session.record();action();await flush()}
function perform(action:()=>void){if(importing.value)return;void immediate(action).catch(()=>{})}
async function back(){try{await flush();for(const id of replacedAssetCandidates)await pruneReplacedModel(id);emit('back')}catch{/* keep the editor open */}}
async function focusIssue(issue:ValidationIssue){
  if(issue.carriageId)selectedCarriageId.value=issue.carriageId
  const field=issue.field||'';tab.value=field.includes('placement')||field.includes('partRules')?'placement':/model|asset|texture|material/i.test(field)?'models':'general'
  if (field.startsWith('mtr3')) {
    treeTab.value = 'consist'
    await changeConsistProfile('mtr3')
  }
  const matching=layers.value.find(layer=>layer.id===issue.layerId||field.includes(layer.id));if(matching)selectedLayerId.value=matching.id
  if(field.startsWith('partRules.'))selectedPartId.value=field.slice('partRules.'.length)
  if(field.includes('material'))treeTab.value='materials'
  await nextTick();const input=editorRoot.value?.querySelector<HTMLInputElement>(`[data-field="${CSS.escape(field)}"]`);input?.focus();input?.scrollIntoView({block:'nearest'})
}
defineExpose({flush,focusIssue})
function uniqueId(base:string){const used=new Set(train.value?.carriages.map(car=>car.exportId));let value=base;let n=2;while(used.has(value))value=`${base}_${n++}`;return value}
function keepCarriageListFocus() {
  if (!document.activeElement?.closest('.carriage-cards')) return
  void nextTick(() => editorRoot.value?.querySelector<HTMLElement>('.carriage-card.active')?.focus())
}
function addCarriage(){perform(()=>{if(!train.value)return;const number=train.value.carriages.length+1;const item:CarriageDefinition={id:crypto.randomUUID(),exportId:uniqueId(`carriage_${number}`),name:`${t('carriage')} ${number}`,length:20,width:3,bogie1Position:7,bogie2Position:-7,couplingPadding1:0,couplingPadding2:0,end1:{gangway:false,barrier:false},end2:{gangway:false,barrier:false},placement:{preset:'all',offset:0,whitelist:'',blacklist:''},bodyModels:[],bogie1Models:[],bogie2Models:[]};train.value.carriages.push(item);selectedCarriageId.value=item.id})}
function addExistingCarriage(source: CarriageDefinition, mode: 'copy' | 'reference', duplicate = false) {
  const current = train.value
  if (!current) return
  const sharedId = source.sharedId ?? source.id
  if (mode === 'reference' && current.carriages.some(car => (car.sharedId ?? car.id) === sharedId)) return
  perform(() => {
    const item = JSON.parse(JSON.stringify(source)) as CarriageDefinition
    item.id = crypto.randomUUID()
    item.exportId = uniqueId(duplicate ? `${source.exportId}_copy` : source.exportId)
    item.sharedId = mode === 'reference' ? sharedId : undefined
    if (duplicate) item.name += ` ${t('copySuffix')}`
    if (mode === 'reference') item.placement = { preset: 'all', offset: 0, whitelist: '', blacklist: '' }
    for (const layer of [...item.bodyModels, ...item.bogie1Models, ...item.bogie2Models]) {
      if (mode === 'copy') layer.id = crypto.randomUUID()
      else layer.partRules = {}
    }
    current.carriages.push(item)
    selectedCarriageId.value = item.id
    keepCarriageListFocus()
    void loadAssets()
  })
}
function duplicateCarriage() {
  if (carriage.value) addExistingCarriage(carriage.value, 'copy', true)
}

const carriagePicker = ref<{ mode: 'copy' | 'reference'; choices?: { train: TrainDefinition; carriage: CarriageDefinition }[] }>()
const carriageSourcesMenu = ref<HTMLElement>()
const carriageSourceSearch = ref<HTMLInputElement>()
const carriageSourceQuery = ref('')
const carriageSourceThumbnails = ref<Record<string, string>>({})
const filteredCarriageSources = computed(() => {
  const terms = carriageSourceQuery.value.trim().toLowerCase().split(/\s+/).filter(Boolean)
  return carriagePicker.value?.choices?.filter(({ train, carriage }) => {
    const searchable = `${train.name} ${carriage.name} ${carriage.exportId}`.toLowerCase()
    return terms.every(term => searchable.includes(term))
  }) ?? []
})
function clearCarriageSourceThumbnails() {
  Object.values(carriageSourceThumbnails.value).forEach(url => URL.revokeObjectURL(url))
  carriageSourceThumbnails.value = {}
}
watch(carriagePicker, clearCarriageSourceThumbnails, { flush: 'sync' })
onBeforeUnmount(clearCarriageSourceThumbnails)
async function openCarriagePicker(mode: 'copy' | 'reference') {
  carriageSourcesMenu.value?.hidePopover()
  carriageSourceQuery.value = ''
  carriagePicker.value = { mode }
  const request = carriagePicker.value
  void nextTick(() => carriageSourceSearch.value?.focus())
  try {
    const project = await getProject(props.projectPath)
    const entries = project.content.filter(entry => entry.kind === 'train' && entry.id !== props.entry.id)
    const trains = await Promise.all(entries.map(entry => getTrain(props.projectPath, entry.id)))
    if (request !== carriagePicker.value) return
    const used = new Set(train.value?.carriages.map(car => car.sharedId ?? car.id))
    request.choices = trains.flatMap(train => train.carriages
      .filter(car => mode === 'copy' || !used.has(car.sharedId ?? car.id))
      .map(carriage => ({ train, carriage })))
    const hashes = new Set(request.choices.flatMap(({ carriage }) => carriage.thumbnailHash ? [carriage.thumbnailHash] : []))
    for (const hash of hashes) {
      void getImageAsset(hash).then(bytes => {
        if (!alive || request !== carriagePicker.value) return
        carriageSourceThumbnails.value[hash] = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }))
      }).catch(() => { /* Keep the placeholder when the thumbnail is unavailable. */ })
    }
  } catch (cause) {
    if (request !== carriagePicker.value) return
    carriagePicker.value = undefined
    emit('error', message(cause))
  }
}
function pickCarriage(source: CarriageDefinition) {
  const mode = carriagePicker.value?.mode
  if (!mode) return
  carriagePicker.value = undefined
  addExistingCarriage(source, mode)
}
function removeCarriage() {
  perform(() => {
    const current = train.value
    const removed = carriage.value
    if (!current || !removed || current.carriages.length === 1) return
    current.carriages = current.carriages.filter(item => item.id !== removed.id)
    current.previewConsist = current.previewConsist.filter(item => item.carriageId !== removed.id)
    selectedCarriageId.value = current.carriages[0]!.id
    if (!legacyPreview.value && isWholeTrain.value) restoreConsistSelection()
    keepCarriageListFocus()
  })
}
function moveCarriage(direction:-1|1){perform(()=>{if(!train.value||!carriage.value)return;const index=train.value.carriages.indexOf(carriage.value);const next=index+direction;if(next<0||next>=train.value.carriages.length)return;[train.value.carriages[index],train.value.carriages[next]]=[train.value.carriages[next]!,train.value.carriages[index]!]})}
function selectLayer(layer:ModelLayer){selectModel(layer.id);tab.value='models'}
function selectPart(partId: string, layerId = selectedLayerId.value, carriageId = selectedCarriageId.value, instanceKey = '') {
  selectedCarriageId.value = carriageId
  selectModel(layerId, partId, instanceKey)
  if (partId && tab.value === 'general') tab.value = 'models'
}
function clearSelection(){selectModel('')}
function selectTree(layerId:string,partId?:string){const layer=layers.value.find(item=>item.id===layerId);if(!layer)return;if(partId)selectPart(partId,layerId);else selectLayer(layer)}
function setTreeVisibility(targets: VisibilityTarget[], visible: boolean) {
  perform(() => setModelVisibility(layers.value, targets, visible))
}
function toggleVisibility(layerId: string) {
  const layer = layers.value.find(item => item.id === layerId)
  if (layer) setTreeVisibility([{ layerId }], !layer.visible)
}
function restoreThumbnails(restored: TrainDefinition, current: TrainDefinition) {
  for (const car of restored.carriages) {
    const previous = current.carriages.find(item => item.id === car.id)
    const hasModel = hasModels(car)
    car.thumbnailHash = hasModel ? previous?.thumbnailHash : undefined
    car.thumbnailModelSignature = hasModel ? previous?.thumbnailModelSignature : undefined
    const thumbnail = thumbnails.value[car.id]
    if (!hasModel && thumbnail) {
      URL.revokeObjectURL(thumbnail)
      delete thumbnails.value[car.id]
    }
  }
}
function editorShortcut(event:KeyboardEvent){
  if(importing.value||loading.value)return
  const target=event.target instanceof HTMLElement ? event.target : undefined
  const input=target?.closest('input,textarea,select,[contenteditable=true]')
  if (carriagePicker.value) {
    if (event.key === 'Escape') carriagePicker.value = undefined
    return
  }
  if (!input && !event.altKey && !event.shiftKey && target?.closest('.carriage-cards, .carriage-actions')) {
    if (event.key === 'Delete' && !event.ctrlKey && !event.metaKey) {
      event.preventDefault()
      if (!event.repeat) removeCarriage()
      return
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'd') {
      event.preventDefault()
      if (!event.repeat) duplicateCarriage()
      return
    }
  }
  if(input||event.ctrlKey||event.metaKey||event.altKey)return
  if(event.key.toLowerCase()==='f')fitPreview()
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
  if (importing.value) return
  operationPromise=addModelImpl(slot,replace).finally(()=>{operationPromise=undefined});return operationPromise
}
async function openAssetPicker(value:NonNullable<typeof picker.value>){
  assetQuery.value='';picker.value=value
  try { await loadAssetChoices(value.kind) }
  catch(cause) { if(picker.value)emit('error',message(cause)) }
}
function applyModelEdit(result: Awaited<ReturnType<typeof importModel>>, previousAssetId?: string) {
  assets.value[result.asset.id] = result.asset
  session.applyDocument(result.train)
  selectModel(result.layerId)
  session.record()
  queueReplacedModel(previousAssetId, result.asset.id)
  emit('changed', { ...props.entry, updatedAt: Date.now() })
  emit('status', 'saved')
}
const replacedAssetCandidates=new Set<string>()
function queueReplacedModel(previousId:string|undefined,nextId:string){if(previousId&&previousId!==nextId&&!previousId.startsWith('fixture-'))replacedAssetCandidates.add(previousId)}
async function pruneReplacedModel(previousId:string){
  try{
    const old=(await listAssets(props.projectPath)).models.find(item=>item.id===previousId)
    if(old&&!old.references.length){await deleteAsset('model',previousId);delete assets.value[previousId]}
  }catch(cause){emit('error',message(cause))}
}
function useAsset(id: string) {
  if (importing.value) return
  operationPromise = useAssetImpl(id).finally(() => { operationPromise = undefined })
  return operationPromise
}
async function useAssetImpl(id:string){
  const target=picker.value;if(!target||!train.value)return
  picker.value=undefined;importing.value=true
  try{
    if(target.kind==='model'){
      const carriageId = carriage.value?.id
      if (!carriageId) return
      await flushEdits()
      emit('status', 'saving')
      const result = await attachModelAsset(props.projectPath, train.value.id, carriageId, target.slot, id, train.value.revision, target.replace?.id)
      if (alive) applyModelEdit(result, target.replace?.assetId)
    }else{setTextureHash(target.materialId,target.channel,id);await flushEdits()}
  }catch(cause){emit('error',message(cause));emit('status','failed')}
  finally{importing.value=false}
}
async function addModelImpl(slot:'body'|'bogie1'|'bogie2',replace?:ModelLayer){
  if(!train.value||!carriage.value||importing.value)return
  const carriageId = carriage.value.id
  importing.value=true
  try{
    const source=await chooseModelImport();if(!source)return
    await flushEdits()
    emit('status', 'saving')
    const result = await importModel(train.value.id, carriageId, slot, source.path, source.overrides, train.value.revision, replace?.id)
    if (alive) applyModelEdit(result, replace?.assetId)
  }catch(cause){emit('error',message(cause));emit('status','failed')}finally{importing.value=false}
}
function replaceTexture(materialId:string,channel?:TextureChannel){operationPromise=replaceTextureImpl(materialId,channel).finally(()=>{operationPromise=undefined});return operationPromise}
async function replaceTextureImpl(materialId:string,channel?:TextureChannel){
  const layer=selectedLayer.value
  if(!layer||importing.value)return
  importing.value=true
  try{const hash=await chooseTextureImport(flushEdits);if(!hash)return;setMaterialTexture(layer,materialId,hash,channel);await flushEdits()}
  catch(cause){emit('error',message(cause))}finally{importing.value=false}
}
function setTextureHash(materialId:string,channel:TextureChannel|undefined,hash:string){
  const layer=selectedLayer.value;if(!layer)return
  setMaterialTexture(layer,materialId,hash,channel)
}
function editMaterial(materialId:string,properties:MaterialProperties,commit=true){
  const layer=selectedLayer.value
  if(!importing.value&&layer)session.editMaterial(layer, materialId, properties, commit)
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
const carriageFocused = ref(false)
function fitPreview() {
  carriageFocused.value = false
  if (viewportReady.value) viewport.value?.fitView(isWholeTrain.value || legacyPreview.value)
  else frameOnReady = true
}
function onViewportReady() {
  viewportReady.value = true
  if (!frameOnReady) return
  frameOnReady = false
  fitPreview()
}
async function changeViewMode(mode: typeof viewMode.value) {
  if (mode === 'consist') treeTab.value = 'consist'
  if (mode === viewMode.value) return
  if (mode === 'consist' && !legacyPreview.value) restoreConsistSelection()
  viewMode.value = mode
  selectedInstanceKey.value = ''
  await nextTick()
  fitPreview()
}
async function changeConsistProfile(profile: typeof consistProfile.value) {
  if (profile === consistProfile.value) return
  consistProfile.value = profile
  clearSelection()
  await nextTick()
  await pendingLegacyPreview
  if (!alive || profile !== consistProfile.value) return
  if (legacyPreview.value && activeLegacySlot.value) selectLegacySlot(activeLegacySlot.value.index, false)
  if (!legacyPreview.value && recommendedSelection.value) selectedCarriageId.value = recommendedSelection.value.carriage.id
  await nextTick()
  fitPreview()
}
async function updateLegacyCount(input: HTMLInputElement) {
  const count = input.valueAsNumber
  legacyCount.value = Number.isFinite(count) ? Math.max(1, Math.min(64, Math.round(count))) : undefined
  input.value = String(legacyCount.value ?? defaultLegacyCount.value)
  await nextTick()
  await pendingLegacyPreview
  if (!alive || !legacyPreview.value) return
  legacySlotIndex.value = Math.max(0, Math.min(legacySlotIndex.value, legacySlots.value.length - 1))
  if (activeLegacySlot.value) selectLegacySlot(activeLegacySlot.value.index, false)
  void nextTick(fitPreview)
}
function focusCarriage(z: number, length: number, width: number) {
  if (!isWholeTrain.value) return
  frameOnReady = false
  viewport.value?.panToCarriage(z, length, width, !carriageFocused.value)
  carriageFocused.value = true
}
function toggleConsistSelection(index: number, fitAfterDeselect = true) {
  const currentIndex = legacyPreview.value ? activeLegacySlot.value?.index : selectedInstance.value
  if (isWholeTrain.value && carriageFocused.value && currentIndex === index) {
    clearSelection()
    carriageFocused.value = false
    if (fitAfterDeselect) fitPreview()
    return
  }
  if (legacyPreview.value) selectLegacySlot(index)
  else selectConsistInstance(index)
}
function selectConsistInstance(index: number, pan = true) {
  const item = recommendedInstances.value.find(instance => instance.index === index)
  if (!item) return
  selectedInstance.value = index
  selectedCarriageId.value = item.carriage.id
  selectedInstanceKey.value = ''
  if (pan) focusCarriage(item.z, item.carriage.length, item.carriage.width)
}
function restoreConsistSelection() {
  if (recommendedSelection.value?.carriage.id === selectedCarriageId.value) return
  const item = recommendedInstances.value.find(instance => instance.carriage.id === selectedCarriageId.value)
    ?? recommendedSelection.value ?? recommendedInstances.value[0]
  if (item) selectConsistInstance(item.index, false)
}
function selectLegacySlot(index: number, pan = true) {
  const slot = legacySlots.value[index]
  if (!slot) return
  legacySlotIndex.value = index
  if (slot.carriages.length && !slot.carriages.some(car => car.id === selectedCarriageId.value)) {
    selectedCarriageId.value = slot.carriages[0]!.id
  }
  selectedInstanceKey.value = ''
  if (pan) focusCarriage(slot.z, slot.length, slot.width)
}
function selectLibraryCarriage(id: string) {
  selectedCarriageId.value = id
  if (legacyPreview.value) {
    const slot = activeLegacySlot.value?.carriages.some(car => car.id === id)
      ? activeLegacySlot.value : legacySlots.value.find(item => item.carriages.some(car => car.id === id))
    if (slot) selectLegacySlot(slot.index)
  } else if (isWholeTrain.value) {
    const item = recommendedSelection.value?.carriage.id === id
      ? recommendedSelection.value : recommendedInstances.value.find(instance => instance.carriage.id === id)
    if (item) selectConsistInstance(item.index)
  }
}
function onViewportSelect(selection: { partId: string; layerId: string; carriageId: string; instanceKey?: string }) {
  if (isWholeTrain.value && selection.instanceKey) {
    const index = Number(selection.instanceKey.split(':', 1)[0])
    if (treeTab.value === 'consist' && carriageFocused.value &&
      index === (legacyPreview.value ? activeLegacySlot.value?.index : selectedInstance.value)) {
      toggleConsistSelection(index, false)
      return
    }
    if (legacyPreview.value && (!carriageFocused.value || treeTab.value === 'consist' || activeLegacySlot.value?.index !== index)) selectLegacySlot(index)
    if (!legacyPreview.value && (!carriageFocused.value || treeTab.value === 'consist' || selectedInstance.value !== index)) selectConsistInstance(index)
  }
  selectPart(selection.partId, selection.layerId, selection.carriageId, selection.instanceKey)
}
const addCarriageMenu = ref<HTMLElement>()
const slotActionsMenu = ref<HTMLElement>()
function toggleConsistMenu(event: MouseEvent, menu: HTMLElement | undefined) {
  if (!menu || !(event.currentTarget instanceof HTMLElement)) return
  if (menu.matches(':popover-open')) {
    menu.hidePopover()
    return
  }
  showConsistMenu(menu, event.currentTarget)
}
function showConsistMenu(menu: HTMLElement, source: HTMLElement, point?: { x: number; y: number }) {
  const anchor = source.getBoundingClientRect()
  if (!menu.matches(':popover-open')) menu.showPopover({ source })
  const { width, height } = menu.getBoundingClientRect()
  const left = point?.x ?? anchor.left
  const bottom = point?.y ?? anchor.bottom + 6
  const top = point?.y ?? anchor.top - 6
  menu.style.left = Math.max(8, Math.min(left, window.innerWidth - width - 8)) + 'px'
  menu.style.top = (bottom + height + 8 < window.innerHeight ? bottom : Math.max(8, top - height)) + 'px'
}
async function openSlotContextMenu(event: MouseEvent, index: number) {
  const row = event.currentTarget
  if (!(row instanceof HTMLElement)) return
  const source = row.querySelector<HTMLElement>('.slot-select') ?? row
  if (index !== selectedInstance.value || (isWholeTrain.value && !carriageFocused.value)) {
    selectConsistInstance(index)
  }
  await nextTick()
  const menu = slotActionsMenu.value
  if (!menu || !source.isConnected) return
  const point = event.clientX || event.clientY ? { x: event.clientX, y: event.clientY } : undefined
  showConsistMenu(menu, source, point)
}
function addFromCarriageMenu(id: string) {
  addCarriageMenu.value?.hidePopover()
  addInstance(id)
}
function addInstance(carriageId: string) {
  const current = train.value
  if (!current?.carriages.some(car => car.id === carriageId)) return
  perform(() => {
    current.previewConsist.push({ carriageId, reversed: false })
    selectConsistInstance(current.previewConsist.length - 1)
  })
}
function moveInstance(from: number, to: number) {
  const instances = train.value?.previewConsist
  if (!instances?.[from] || to < 0 || to >= instances.length || from === to) return
  perform(() => {
    moveConsistItem(instances, from, to)
    selectConsistInstance(to)
  })
}
function removeInstance() {
  const instances = train.value?.previewConsist
  if (!instances?.[selectedInstance.value]) return
  perform(() => {
    instances.splice(selectedInstance.value, 1)
    selectedInstance.value = Math.min(selectedInstance.value, Math.max(0, instances.length - 1))
    selectConsistInstance(selectedInstance.value)
  })
}
function runSlotAction(action: 'reverse' | 'remove' | 'previous' | 'next') {
  const index = selectedInstance.value
  slotActionsMenu.value?.hidePopover()
  if (action === 'reverse') reverseInstance()
  if (action === 'remove') removeInstance()
  if (action === 'previous') moveInstance(index,index-1)
  if (action === 'next') moveInstance(index,index+1)
}
function reverseInstance(){perform(()=>{const item=train.value?.previewConsist[selectedInstance.value];if(item)item.reversed=!item.reversed})}
function consistPanel() {
  return editorRoot.value?.querySelector<HTMLElement>('.consist-panel')
}
function consistScrollBounds(panel: HTMLElement) {
  const rect = panel.getBoundingClientRect()
  const headerBottom = panel.querySelector('.profile-bar')?.getBoundingClientRect().bottom ?? rect.top
  return { top: Math.max(rect.top, headerBottom), bottom: rect.bottom }
}
function consistSlotCenters(panel: HTMLElement) {
  return Array.from(panel.querySelectorAll<HTMLElement>('.consist-items .slot-row'), row => {
    const rect = row.getBoundingClientRect()
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
  })
}
function updateConsistDropTarget(panel = consistPanel()) {
  if (!consistDrag) return
  const bounds = panel && consistScrollBounds(panel)
  if (!panel || !bounds || consistDrag.y < bounds.top - 24 || consistDrag.y > bounds.bottom + 24) {
    dropIndex.value = undefined
    return
  }
  const pointerY = Math.min(bounds.bottom, Math.max(bounds.top, consistDrag.y))
  const index = nearestConsistSlot(consistSlotCenters(panel), consistDrag.x, pointerY)
  dropIndex.value = index < 0 ? undefined : index
}
function autoScrollConsist() {
  if (!consistDrag?.active) { autoScrollFrame = 0; return }
  const panel = consistPanel()
  if (!panel) { autoScrollFrame = 0; return }
  const { top, bottom } = consistScrollBounds(panel)
  if (consistDrag.y < top - 24 || consistDrag.y > bottom + 24) {
    autoScrollFrame = requestAnimationFrame(autoScrollConsist)
    return
  }
  const edge = Math.min(48, (bottom - top) / 2)
  let delta = 0
  if (consistDrag.y < top + edge) delta = -Math.min(18, (top + edge - consistDrag.y) / 3)
  else if (consistDrag.y > bottom - edge) delta = Math.min(18, (consistDrag.y - (bottom - edge)) / 3)
  if (delta) {
    panel.scrollTop += delta
    updateConsistDropTarget(panel)
  }
  autoScrollFrame = requestAnimationFrame(autoScrollConsist)
}
function beginConsistDrag(event: PointerEvent, index: number) {
  suppressClick = false
  if (consistDrag) finishConsistDrag()
  if (event.button !== 0 || !event.isPrimary || importing.value || loading.value) return
  if ((event.target as Element | null)?.closest('.slot-menu')) return
  consistDrag = { pointerId: event.pointerId, from: index, startX: event.clientX, startY: event.clientY, x: event.clientX, y: event.clientY, active: false }
  window.addEventListener('pointermove', moveConsistDrag)
  window.addEventListener('pointerup', endConsistDrag)
  window.addEventListener('pointercancel', finishConsistDrag)
  window.addEventListener('keydown', cancelConsistDragKey)
}
function moveConsistDrag(event: PointerEvent) {
  if (!consistDrag || event.pointerId !== consistDrag.pointerId) return
  consistDrag.x = event.clientX
  consistDrag.y = event.clientY
  if (!consistDrag.active) {
    if (Math.hypot(event.clientX - consistDrag.startX, event.clientY - consistDrag.startY) < 6) return
    consistDrag.active = true
    reordering.value = true
    dragIndex.value = consistDrag.from
    autoScrollFrame = requestAnimationFrame(autoScrollConsist)
  }
  event.preventDefault()
  updateConsistDropTarget()
}
function endConsistDrag(event: PointerEvent) {
  if (!consistDrag || event.pointerId !== consistDrag.pointerId) return
  const { from, active } = consistDrag
  const to = dropIndex.value
  finishConsistDrag()
  if (active && to !== undefined && to !== from) {
    suppressClick = true
    suppressClickAt = Date.now()
    moveInstance(from, to)
  }
}
function cancelConsistDragKey(event: KeyboardEvent) { if (event.key === 'Escape') finishConsistDrag() }
function finishConsistDrag() {
  window.removeEventListener('pointermove', moveConsistDrag)
  window.removeEventListener('pointerup', endConsistDrag)
  window.removeEventListener('pointercancel', finishConsistDrag)
  window.removeEventListener('keydown', cancelConsistDragKey)
  cancelAnimationFrame(autoScrollFrame)
  autoScrollFrame = 0
  consistDrag = undefined
  dragIndex.value = undefined
  dropIndex.value = undefined
  reordering.value = false
}
function swallowConsistClick(event: MouseEvent) {
  if (!suppressClick) return
  const recent = Date.now() - suppressClickAt < 400
  suppressClick = false
  if (!recent) return
  event.preventDefault()
  event.stopPropagation()
}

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
  <fieldset v-if="train" ref="editorRoot" :class="['train-editor',{'consist-reordering':reordering}]" :disabled="importing || loading">
    <EditorWorkspace ref="workspace" layout="vehicle" :style="{'--scene-panel-height': `${scenePanelHeight}px`}">
      <template #toolbar>
        <header class="editor-toolbar">
          <div class="tool-group history-tools"><button :disabled="!canUndo" :title="`${t('undo')} (Ctrl+Z)`" @click="travelHistory('undo')"><Undo2 :size="17" /><span>{{ t('undo') }}</span></button><button :disabled="!canRedo" :title="`${t('redo')} (Ctrl+Shift+Z)`" @click="travelHistory('redo')"><Redo2 :size="17" /><span>{{ t('redo') }}</span></button></div>

          <div class="tool-group view-tools"><label class="camera-picker"><Box :size="17" /><select v-model="cameraView" :aria-label="t('perspective')"><option v-for="view in (['perspective','front','back','left','right','top'] as const)" :key="view" :value="view">{{ t(view==='back'?'viewBack':view) }}</option></select></label><button :class="{active:showGrid}" @click="showGrid=!showGrid"><Grid3X3 :size="17" /><span>{{ t('grid') }}</span></button><button :class="{active:showRails}" :aria-pressed="showRails" @click="showRails=!showRails"><TrainTrack :size="17" /><span>{{ t('showRails') }}</span></button><button :class="{active:wireframe}" @click="wireframe=!wireframe"><BoxSelect :size="17" /><span>{{ t('wireframe') }}</span></button><button @click="fitPreview"><Maximize :size="17" /><span>{{ t('fitView') }}</span></button></div>
          <ViewportModeControls v-model:mode="renderMode" v-model:settings="viewportSettings[renderMode]" v-model:show-grid="showGrid" v-model:wireframe="wireframe" />
          <div class="tool-spacer" /><button class="editor-export" @click="emit('export')"><Upload :size="18" />{{ t('exportPack') }}</button>
        </header>
      </template>
      <template #before-body>
        <div v-if="resourcesLoading" class="editor-load-strip"><LoadingProgress :label="t('loadingAssets')" :current="resourceDone" :total="resourceTotal" /></div>
      </template>
      <template #sidebar>
        <div class="train-identity"><div class="train-thumbnail"><img :src="thumbnails[selectedCarriageId] || '/images/train-placeholder.svg'" alt="" /></div><div><strong>{{ train.name }}</strong><span>{{ train.exportId }}</span></div></div>
        <label class="carriage-search"><Search :size="15" /><input v-model="carriageQuery" :placeholder="t('searchCarriages')" /></label>
        <div class="panel-heading">
          <strong>{{ t('carriages') }}</strong>
          <div class="carriage-sources">
            <button @click="addCarriage"><Plus :size="15" />{{ t('add') }}</button>
            <button :aria-label="t('carriageSourceActions')" :title="t('carriageSourceActions')" @click="toggleConsistMenu($event,carriageSourcesMenu)"><ChevronDown :size="13" /></button>
          </div>
          <div ref="carriageSourcesMenu" popover class="consist-menu carriage-sources-menu" :aria-label="t('carriageSourceActions')">
            <button autofocus @click="openCarriagePicker('copy')"><Copy :size="14" />{{ t('copyCarriageFrom') }}</button>
            <button @click="openCarriagePicker('reference')"><Link2 :size="14" />{{ t('referenceCarriage') }}</button>
          </div>
        </div>
        <TransitionGroup name="carriage-order" tag="div" class="carriage-cards">
          <button v-for="item in filteredCarriages" :key="item.id" :class="['carriage-card',{active:item.id===selectedCarriageId}]" @click="selectLibraryCarriage(item.id)">
            <span class="carriage-preview"><img :src="thumbnails[item.id] || '/images/train-placeholder.svg'" alt="" /></span><span class="carriage-copy"><strong>{{ item.name }}</strong><small v-if="item.sharedId">{{ t('sharedCarriage') }}</small><small>{{ item.exportId }} · {{ item.length }} m</small></span><span class="carriage-number">{{ train.carriages.indexOf(item) + 1 }}</span>
          </button>
        </TransitionGroup>
        <div class="carriage-actions"><button :title="t('moveUp')" @click="moveCarriage(-1)"><ArrowUp :size="16" /></button><button :title="t('moveDown')" @click="moveCarriage(1)"><ArrowDown :size="16" /></button><button :title="t('duplicate')" @click="duplicateCarriage"><Copy :size="16" /><span>{{ t('duplicate') }}</span></button><button :title="t('delete')" :disabled="train.carriages.length===1" @click="removeCarriage"><Trash2 :size="16" /><span>{{ t('delete') }}</span></button></div>
      </template>
      <template #viewport>
        <ModelViewport v-if="mountViewport && !assetsLoading" ref="viewport" :assets="viewportAssets" :guides="viewportGuides" :show-carriage-footprint="showCarriageFootprint" :show-special-parts="showSpecialParts" :selected-part-ids="selectedPartIds" :door-offsets="editorMode === 'animation' ? doorOffsets : undefined" :selected-layer="selectedLayerId" :selected-instance-key="viewportSelectedInstance" :render-mode="renderMode" :settings="viewportSettings[renderMode]" :camera-view="cameraView" :show-rails="showRails" :preview-rail="previewRail" :built-in-rail-id="isBuiltInRailId(railModelId) ? railModelId : ''" :show-grid="showGrid" :wireframe="wireframe" :vehicle-lights-on="vehicleLightsOn" :thumbnail-carriage-id="editorMode === 'model' && !isWholeTrain && !legacyPreview && !importing && !picker ? selectedCarriageId : undefined" :thumbnail-model-signature="thumbnailModelSignature" :thumbnail-saved-signature="carriage?.thumbnailHash ? carriage.thumbnailModelSignature : undefined" @select="onViewportSelect" @clear-selection="clearSelection" @error="emit('error',$event)" @thumbnail="onThumbnail" @progress="(done,total)=>{if(done===0)viewportReady=false;previewDone=done;previewTotal=total}" @ready="onViewportReady" /><div v-if="assetsLoading || !viewportReady" class="viewport-loading"><LoadingProgress :label="assetsLoading?t('loadingAssets'):t('loadingPreview')" :current="assetsLoading?resourceDone:previewDone" :total="assetsLoading?resourceTotal:previewTotal" /></div><div v-if="renderMode==='minecraft'" :class="['environment-caption',{'with-warning':selectedAsset?.warnings.length}]" :title="t('minecraftPreviewHint')">{{ t('minecraftScale') }}</div><div class="viewport-controls"><select v-model="editorMode" class="editor-mode" :aria-label="t('editorMode')"><option value="model">{{ t('modelMode') }}</option><option value="animation">{{ t('animationMode') }}</option></select>
          <div class="viewport-scope" role="group" :aria-label="t('previewScope')">
            <button :aria-pressed="!isWholeTrain" @click="changeViewMode('single')">{{ t('singleCarriage') }}</button>
            <button :aria-pressed="isWholeTrain" @click="changeViewMode('consist')">{{ t('wholeTrain') }}</button>
          </div>
        </div><div v-if="selectedAsset?.warnings.length" class="model-warning"><AlertTriangle :size="15" />{{ selectedAsset.warnings.join(' ') }}</div>
      </template>
      <template #tree>
        <div class="hierarchy-tabs">
          <button :class="{active:treeTab==='consist'}" :aria-pressed="treeTab==='consist'" @click="treeTab='consist'">{{ t('consist') }}</button>
          <span class="hierarchy-divider" aria-hidden="true" />
          <button :class="{active:treeTab==='model'}" :aria-pressed="treeTab==='model'" @click="treeTab='model'">{{ t('modelTree') }}</button>
          <button :class="{active:treeTab==='materials'}" :aria-pressed="treeTab==='materials'" @click="treeTab='materials'">{{ t('materials') }}</button>
        </div>
        <section v-if="treeTab==='consist'" class="consist-panel" :aria-label="t('consist')" @click.capture="swallowConsistClick">
          <div class="consist-heading profile-bar" role="group" :aria-label="t('consistProfile')">
            <select class="profile-select" :aria-label="t('consistProfile')" :value="consistProfile" @change="changeConsistProfile(($event.target as HTMLSelectElement).value as typeof consistProfile)">
              <option value="recommended">{{ t('recommendedConsist') }}</option>
              <option value="mtr3">{{ t('mtr3Nte') }}</option>
            </select>
          </div>
          <template v-if="legacyPreview">
            <div class="consist-heading legacy-settings">
              <label>{{ t('baseTrainType') }}<input data-field="mtr3BaseTrainType" v-model="train.mtr3BaseTrainType" placeholder="sp1900" /></label>
              <label>{{ t('previewCarCount') }}<input type="number" min="1" max="64" :value="legacyCount ?? defaultLegacyCount" @change="updateLegacyCount($event.target as HTMLInputElement)" /></label>
              <button :disabled="!carriage" @click="editorMode='model';tab='placement'">{{ t('placement') }}</button>
            </div>
            <div class="consist-items">
              <button class="slot-select legacy-slot" v-for="slot in legacySlots" :key="slot.index" :aria-pressed="(!isWholeTrain || carriageFocused) && activeLegacySlot?.index===slot.index" @click="toggleConsistSelection(slot.index)">
                <span>{{ slot.index + 1 }}</span>{{ slot.carriages.map(car=>car.name).join(', ') || t('emptyCarSlot') }}
              </button>
            </div>
            <p class="consist-note">{{ t('mtr3PreviewHint') }} {{ t('mtr3LengthHint') }}</p>
          </template>
          <template v-else>
            <TransitionGroup name="consist-order" tag="div" class="consist-items">
              <div v-for="(instance,index) in train.previewConsist" :key="consistKey(instance)" class="slot-row" :class="{selected:(!isWholeTrain || carriageFocused) && selectedInstance===index, 'drop-target':dropIndex===index && dragIndex!==undefined && dragIndex!==index, 'drop-after':dropIndex===index && dragIndex!==undefined && index>dragIndex, 'drag-source':dragIndex===index}"
                @contextmenu.prevent="openSlotContextMenu($event,index)" @pointerdown="beginConsistDrag($event,index)">
                <button class="slot-select" :aria-pressed="(!isWholeTrain || carriageFocused) && selectedInstance===index" @click="toggleConsistSelection(index)">
                  <span class="slot-number">{{ String(index+1).padStart(2,'0') }}</span>
                  <img draggable="false" :class="{reversed:instance.reversed}" :src="thumbnails[instance.carriageId] || '/images/train-placeholder.svg'" alt="" />
                  <span class="slot-name">{{ train.carriages.find(item=>item.id===instance.carriageId)?.name }}</span>

                </button>
                <button v-if="(!isWholeTrain || carriageFocused) && selectedInstance===index" class="slot-menu"
                  :aria-label="t('carriageActions')" @click="toggleConsistMenu($event,slotActionsMenu)">
                  <span aria-hidden="true">···</span>
                </button>
              </div>
              <button key="add" class="add-slot" @click="toggleConsistMenu($event,addCarriageMenu)">
                <Plus :size="14" />{{ t('addCarriageToConsist') }}
              </button>
            </TransitionGroup>
            <div ref="addCarriageMenu" popover class="consist-menu add-carriage-menu" :aria-label="t('carriageToAdd')">
              <button v-for="(car,index) in train.carriages" :key="car.id" :autofocus="index===0" @click="addFromCarriageMenu(car.id)">
                <img :src="thumbnails[car.id] || '/images/train-placeholder.svg'" alt="" />
                <span>{{ car.name }}</span>
                <Plus :size="13" />
              </button>
            </div>
            <div v-if="(!isWholeTrain || carriageFocused) && train.previewConsist[selectedInstance]" :key="selectedInstance"
              ref="slotActionsMenu" popover class="consist-menu slot-actions-menu" :aria-label="t('carriageActions')">
              <button autofocus @click="runSlotAction('reverse')"><RotateCcw :size="14" />{{ t('reverseCarriage') }}</button>
              <button v-if="selectedInstance>0" @click="runSlotAction('previous')"><ArrowLeft :size="14" />{{ t('moveEarlier') }}</button>
              <button v-if="selectedInstance+1<train.previewConsist.length" @click="runSlotAction('next')"><ArrowRight :size="14" />{{ t('moveLater') }}</button>
              <button class="remove-slot-action" @click="runSlotAction('remove')"><Trash2 :size="14" />{{ t('removeFromConsist') }}</button>
            </div>
          </template>
        </section>
        <template v-else>
          <label class="tree-search"><Search :size="14" /><input v-model="partQuery" :placeholder="t('searchParts')" /></label>
          <ModelHierarchy v-if="treeTab==='model'" :storage-key="`mtr-pack-studio:tree:${projectPath}:${entry.id}:${selectedCarriageId}`" :name="carriage?.name || ''" :layers="layers" :assets="assets" :query="partQuery" :selected-layer="selectedLayerId" :selected-part="selectedPartId" @select="selectTree" @visibility="setTreeVisibility" />
          <div v-else class="materials-list"><div v-if="!selectedAsset" class="tree-empty">{{ t('selectModelLayer') }}</div><template v-else><MaterialEditor v-for="material in selectedAsset.materials" :key="material.id" :material="material" :binding="selectedLayer?.materialBindings.find(item=>item.materialId===material.id)" @change="(properties,commit) => editMaterial(material.id,properties,commit)" @texture="replaceTexture(material.id,$event)" @pick="openAssetPicker({kind:'texture',materialId:material.id,channel:$event})" @reset="resetTexture(material.id)" /></template></div>
        </template>
      </template>
      <template #status>
        <footer class="editor-status"><span>{{ layers.length }} {{ t('modelLayers') }}</span><i /> <span>{{ triangleCount.toLocaleString() }} {{ t('triangles') }}</span><i /><span>{{ t('unitsMetres') }}</span><i /><span>+Z {{ t('forward') }}</span><button class="status-back" @click="back"><ArrowLeft :size="13" />{{ t('trains') }}</button><span class="status-right"><Grid3X3 :size="13" />{{ t('gridSize') }}</span></footer>
      </template>
      <template #scene-settings>
        <section class="scene-panel" :aria-label="t('sceneSettings')"><header class="scene-panel-title">{{ t('sceneSettings') }}</header><div class="scene-panel-content"><SceneSettingsPanel v-model:mode="renderMode" v-model:settings="viewportSettings[renderMode]" v-model:show-grid="showGrid" v-model:wireframe="wireframe" v-model:show-rails="showRails" v-model:show-carriage-footprint="showCarriageFootprint" v-model:show-special-parts="showSpecialParts" v-model:rail-model-id="railModelId" :rail-options="projectRails" /></div></section>
        <div class="inspector-splitter" role="separator" aria-orientation="horizontal" :aria-label="t('resizeScenePanel')" :aria-valuenow="scenePanelHeight" :aria-valuemin="120" :aria-valuemax="Math.max(120,(inspector?.clientHeight ?? 600)-140)" tabindex="0" @pointerdown="startSceneResize" @pointermove="moveSceneResize" @pointerup="stopSceneResize" @pointercancel="stopSceneResize" @keydown="sceneResizeKey"><span /></div>
      </template>
      <template #inspector>
        <div class="inspector-properties">
        <DoorPreviewPanel :active="editorMode === 'animation'" :carriage-id="selectedCarriageId" :target="selectedDoorTarget" :layers="carriage?.bodyModels ?? []" @offsets="doorOffsets = $event" @update="editDoorAnimation" />
        <nav v-show="editorMode === 'model'" class="inspector-tabs"><button v-for="item in (['general','models','placement'] as Tab[])" :key="item" :class="{active:tab===item}" @click="tab=item">{{ t(item === 'models' ? 'modelsShort' : item === 'placement' ? 'placementShort' : item) }}</button></nav>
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
          <template v-else-if="tab==='models' && carriage"><section v-if="selectedLayer" class="inspector-section"><h2>{{ t('renderStage') }}</h2><p class="inspector-hint">{{ t('renderStageHint') }}</p><label>{{ t('modelLayer') }}<select :value="selectedLayer.renderStage || 'EXTERIOR'" @change="selectedLayer.renderStage=($event.target as HTMLSelectElement).value as RenderStage"><option v-for="stage in renderStages" :key="stage.value" :value="stage.value">{{ stage.label }}</option></select></label><label v-if="selectedPartId">{{ t('parts') }}<select :value="selectedPartRenderStage" @change="setPartRenderStage(($event.target as HTMLSelectElement).value)"><option v-if="selectedPartRenderStage === 'mixed'" value="mixed" disabled>{{ t('mixedPartSettings') }}</option><option value="">{{ t('inheritRenderStage') }}</option><option v-for="stage in renderStages" :key="stage.value" :value="stage.value">{{ stage.label }}</option></select></label><label class="switch-row"><span>{{ t('vehicleLights') }}</span><input v-model="vehicleLightsOn" type="checkbox" /></label></section>
            <Mtr4PartEditor v-if="selectedLayer && behaviorObject" :key="`${selectedLayer.id}:${selectedPartIds[0]}`"
              v-bind="behaviorObject" :native-model="selectedAsset?.sourceFormat === 'bbmodel'"
              :body-model="carriage.bodyModels.some(layer => layer.id === selectedLayer?.id)"
              @update="updatePartBehavior" @reset="updatePartBehavior()" />
            <template v-if="selectedLayer && carriage.bodyModels.some(layer => layer.id === selectedLayer?.id)">
              <InterCarModelEditor v-for="{ key, label } in interCarTypes" :key="key" :label="label"
                :model="selectedLayer[key]" :textures="textureChoices"
                @toggle="selectedLayer[key] = selectedLayer[key] ? undefined : newInterCarModel()"
                @load="loadAssetChoices('texture')" @import="index => importInterCarTexture(key, index)"
                @texture="(index, hash) => { const model = selectedLayer?.[key]; if (model) model.textures[index] = hash }"
                @dimension="(field, value) => { const model = selectedLayer?.[key]; if (model) model[field] = value }" />
            </template>
            <section v-for="group in slotGroups" :key="group.key" class="model-card"><div class="model-card-head"><h2>{{ group.label }}</h2><button :disabled="importing" @click="addModel(group.key)"><Upload :size="14" />{{ t('importNewModel') }}</button><button :disabled="importing" @click="openAssetPicker({kind:'model',slot:group.key})">{{ t('chooseFromLibrary') }}</button></div><div v-if="!group.layers.length" class="empty-slot"><FileBox :size="22" /><span>{{ t('noModelAssigned') }}</span></div><div v-for="layer in group.layers" :key="layer.id" :class="['model-layer-card',{active:layer.id===selectedLayerId}]" @click="selectLayer(layer)"><div class="layer-title"><button :aria-label="`${t('toggleVisibility')} ${layer.name}`" @click.stop="toggleVisibility(layer.id)"><component :is="layer.visible?Eye:EyeOff" :size="15" /></button><span><input v-model="layer.name" :aria-label="t('fieldName')" @click.stop /><small>{{ assets[layer.assetId]?.sourceFormat?.toUpperCase() }}</small></span><ChevronRight :size="15" /></div><label class="switch-row"><span><Eye :size="15" />{{ t('visible') }}</span><input :checked="layer.visible" type="checkbox" @change="toggleVisibility(layer.id)" /></label><label class="model-file">{{ t('modelFile') }}<input readonly :value="assets[layer.assetId]?.name || layer.name" /></label><label class="switch-row"><span>{{ t('flipV') }}</span><input v-model="layer.flipTextureV" type="checkbox" /></label><div class="layer-actions"><button @click.stop="addModel(group.key,layer)">{{ t('replaceModel') }}</button><button @click.stop="openAssetPicker({kind:'model',slot:group.key,replace:layer})">{{ t('chooseFromLibrary') }}</button><button :title="t('delete')" @click.stop="removeLayer(layer)"><Trash2 :size="13" /></button></div><button class="binding-row" @click.stop="selectedLayerId=layer.id;treeTab='materials'"><span>{{ t('materialBindings') }}</span><span>{{ assets[layer.assetId]?.materials?.length || 0 }} <ChevronRight :size="14" /></span></button><div v-if="assets[layer.assetId]?.warnings.length" class="inline-warning"><AlertTriangle :size="14" />{{ assets[layer.assetId]?.warnings[0] }}</div></div></section></template>
          <template v-else-if="tab==='placement'"><label v-if="selectedPartId" class="switch-row"><span>{{ t('overridePlacement') }}</span><input type="checkbox" :checked="selectedPartRuleCount === selectedPartIds.length" :indeterminate="selectedPartRuleCount > 0 && selectedPartRuleCount < selectedPartIds.length" @change="setPartOverride(($event.target as HTMLInputElement).checked)" /></label><p v-if="selectedPartId&&!placementRule" class="inspector-hint">{{ t('inheritsPlacement') }}</p><section v-if="placementRule" class="inspector-section"><h2>{{ selectedPartId ? t('partPlacement') : t('carriagePlacement') }}</h2><p class="inspector-hint">{{ selectedPartId ? t('partPlacementHint') : t('carriagePlacementHint') }}</p><label>{{ t('preset') }}<select :value="placementRule.preset" @change="editPlacement('preset',($event.target as HTMLSelectElement).value as CarPlacementRule['preset'])"><option value="all">{{ t('allCars') }}</option><option value="first">{{ t('firstCar') }}</option><option value="last">{{ t('lastCar') }}</option><option value="odd">{{ t('oddCars') }}</option><option value="even">{{ t('evenCars') }}</option><option value="every">{{ t('everyCars') }}</option><option value="custom">{{ t('custom') }}</option></select></label><div v-if="placementRule.preset==='every'" class="field-grid"><label>{{ t('interval') }}<input :value="placementRule.every" @input="editPlacement('every',($event.target as HTMLInputElement).valueAsNumber || undefined)" type="number" min="1" /></label><label>{{ t('offset') }}<input :value="placementRule.offset" @input="editPlacement('offset',($event.target as HTMLInputElement).valueAsNumber || 0)" type="number" /></label></div><template v-if="placementRule.preset==='custom'"><p class="inspector-hint">{{ t('advancedPlacementHint') }}</p><label>{{ t('whitelist') }}<input :value="placementRule.whitelist" @input="editPlacement('whitelist',($event.target as HTMLInputElement).value)" placeholder="1,-1,%2" /></label><label>{{ t('blacklist') }}<input :value="placementRule.blacklist" @input="editPlacement('blacklist',($event.target as HTMLInputElement).value)" placeholder="2,%4" /></label></template></section></template>
        </div>
        </div>
      </template>
    </EditorWorkspace>
    <div v-if="importing" class="editor-busy-progress"><LoadingProgress :label="t('importingAssets')" /></div>
  </fieldset>
  <div v-else class="editor-loading"><button v-if="loadFailed" @click="load">{{ t('retry') }}</button><LoadingProgress v-else :label="t('loadingTrain')" /></div>
  <div v-if="carriagePicker" class="asset-picker-scrim" @click.self="carriagePicker=undefined">
    <section class="asset-picker carriage-source-picker" role="dialog" aria-modal="true"
      :aria-label="t(carriagePicker.mode==='copy' ? 'copyCarriageFrom' : 'referenceCarriage')">
      <header>
        <h2>{{ t(carriagePicker.mode==='copy' ? 'copyCarriageFrom' : 'referenceCarriage') }}</h2>
        <button @click="carriagePicker=undefined">{{ t('cancel') }}</button>
      </header>
      <label class="carriage-source-search">
        <Search :size="15" />
        <input ref="carriageSourceSearch" v-model="carriageSourceQuery" type="search"
          :aria-label="t('searchCarriageSources')" :placeholder="t('searchCarriageSources')" />
      </label>
      <div class="asset-picker-items">
        <LoadingProgress v-if="!carriagePicker.choices" :label="t('loading')" />
        <p v-else-if="!carriagePicker.choices.length">{{ t('noCarriageSources') }}</p>
        <p v-else-if="!filteredCarriageSources.length">{{ t('noCarriageSourceMatches') }}</p>
        <button v-for="choice in filteredCarriageSources" :key="`${choice.train.id}:${choice.carriage.id}`" @click="pickCarriage(choice.carriage)">
          <img :src="carriageSourceThumbnails[choice.carriage.thumbnailHash ?? ''] || '/images/train-placeholder.svg'" alt="" />
          <span><strong>{{ choice.carriage.name }}</strong><small>{{ choice.train.name }}</small></span>
        </button>
      </div>
    </section>
  </div>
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
.train-editor button:focus-visible,.train-editor input:focus-visible,.train-editor select:focus-visible,.train-editor textarea:focus-visible{outline:1px solid #b8bac3;outline-offset:1px}.train-editor:disabled :deep(.editor-workspace__body){opacity:.65}
.editor-toolbar{height:40px;flex:none;display:flex;align-items:center;gap:10px;padding:0 12px;border-bottom:1px solid var(--e-border);background:var(--e-surface)}
.tool-group{display:flex;align-items:center;gap:2px;padding-right:10px;border-right:1px solid var(--e-border);flex:none}
.tool-group button{height:28px;display:flex;align-items:center;gap:6px;padding:0 8px;border:0;border-radius:4px;background:transparent;color:var(--e-muted);font-size:12px;white-space:nowrap}
.tool-group button:hover:not(:disabled),.tool-group button.active{background:var(--e-hover);color:var(--e-text)}.tool-group svg,.editor-export svg{width:15px;height:15px;stroke-width:1.65}.tool-spacer{flex:1;min-width:0}
.camera-picker{height:28px;display:flex;align-items:center;gap:6px;padding:0 6px;color:var(--e-muted)}
.camera-picker select{min-width:0;max-width:116px;border:0;outline:0;background:var(--e-surface);color:var(--e-text);font-size:12px;padding:3px 2px}
.editor-export{height:28px;display:flex;align-items:center;gap:7px;flex:none;padding:0 11px;border:1px solid #d8d9df;border-radius:4px;background:#e4e5e9;color:#202126;font-size:12px;font-weight:600;white-space:nowrap}.editor-export:hover{background:#f4f4f6}
.train-identity{height:64px;flex:none;display:flex;align-items:center;gap:9px;padding:10px 3px;border-bottom:1px solid var(--e-border);margin-bottom:12px}
.train-thumbnail{width:54px;height:40px;flex:none;overflow:hidden;border-radius:4px;background:var(--e-raised)}.train-thumbnail img,.carriage-preview img{width:100%;height:100%;object-fit:contain}
.train-identity>div:last-child{min-width:0;flex:1}.train-identity strong,.train-identity span{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.train-identity strong{font-size:12px;font-weight:600;line-height:1.4}.train-identity span{margin-top:4px;color:var(--e-quiet);font-size:10px}
.carriage-search,.tree-search{height:30px;flex:none;display:flex;align-items:center;gap:7px;padding:0 8px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-bg);color:var(--e-quiet)}
.carriage-search input,.tree-search input{width:100%;min-width:0;padding:0;border:0;outline:0;background:transparent;color:var(--e-text);font-size:12px}.carriage-search input::placeholder,.tree-search input::placeholder{color:var(--e-quiet)}
.panel-heading{height:42px;flex:none;display:flex;align-items:center;justify-content:space-between;padding:0 3px}.panel-heading strong{font-size:12px;font-weight:600;color:var(--e-muted)}
.carriage-sources{display:flex;align-items:center;gap:1px}
.carriage-sources button+button{border-left:1px solid var(--e-border);border-radius:0 4px 4px 0}
.panel-heading .carriage-sources-menu{width:min(144px,calc(100vw - 16px))}
.carriage-source-picker{box-sizing:border-box;padding:12px;background:var(--e-surface,#202124);border-color:var(--e-border,#36373b);border-radius:8px}
.carriage-source-picker header{padding:2px 3px 10px}
.carriage-source-picker h2{font-size:14px;margin:0;font-weight:600}
.carriage-source-picker .carriage-source-search{gap:8px;border-color:var(--e-border,#36373b);border-radius:5px;background:var(--e-bg,#191a1d);color:var(--e-muted,#a0a3ab);padding:7px 9px}
.carriage-source-picker .carriage-source-search:focus-within{border-color:var(--e-muted,#a0a3ab)}
.carriage-source-picker .asset-picker-items{gap:2px;margin-top:7px}
.carriage-source-picker .asset-picker-items button{gap:10px;padding:5px 7px;border:0;border-radius:5px;background:transparent;color:var(--e-text,#edf1f5)}
.carriage-source-picker .asset-picker-items button:hover,.carriage-source-picker .asset-picker-items button:focus-visible{background:var(--e-hover,#2e3037)}
.carriage-source-picker .asset-picker-items img{width:58px;height:34px;flex:none;object-fit:contain;border-radius:3px;background:var(--e-bg,#191a1d)}
.carriage-source-picker .asset-picker-items strong,.carriage-source-picker .asset-picker-items small{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.carriage-source-picker .asset-picker-items span{min-width:0}
.slot-row.drop-target,.slot-row.selected.drop-target{box-shadow:inset 0 0 0 1px var(--e-text)}
.slot-row.drop-target::after{content:"";position:absolute;left:-8px;top:3px;bottom:3px;width:2px;border-radius:2px;background:var(--e-text)}
.slot-row.drop-target.drop-after::after{left:auto;right:-8px}
.slot-row.drag-source{opacity:.4}
.consist-items .slot-select{cursor:grab}
.consist-reordering .slot-select{cursor:grabbing}
.carriage-sources button{display:flex;align-items:center;gap:4px;padding:4px 5px;border:0;border-radius:4px;background:transparent;color:var(--e-muted);font:inherit}.carriage-sources button:hover{background:var(--e-hover);color:var(--e-text)}
.carriage-cards{display:flex;flex-direction:column;gap:4px;flex:1;min-height:0;overflow:auto}
.carriage-order-move,.consist-order-move{transition:transform 200ms var(--motion-ease,ease)}
.carriage-order-enter-active,.carriage-order-leave-active,.consist-order-enter-active,.consist-order-leave-active{transition:opacity 150ms ease,transform 150ms var(--motion-ease,ease)}
.carriage-order-enter-from,.carriage-order-leave-to,.consist-order-enter-from,.consist-order-leave-to{opacity:0;transform:translateY(4px)}
.carriage-card{width:100%;height:72px;min-height:72px;display:flex;align-items:center;gap:9px;padding:8px;border:1px solid transparent;border-radius:5px;background:transparent;color:var(--e-text);text-align:left}.carriage-card:hover{background:var(--e-hover)}
.carriage-card.active{background:var(--e-selected);border-color:#44454d;box-shadow:inset 2px 0 0 #c0c2cb}.carriage-preview{width:72px;height:46px;flex:none;overflow:hidden;border-radius:3px;background:var(--e-bg)}
.carriage-copy{flex:1;min-width:0}.carriage-copy strong,.carriage-copy small{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.carriage-copy strong{font-size:12px;font-weight:500;line-height:1.5}.carriage-copy small{margin-top:4px;font-size:9px;color:var(--e-quiet)}.carriage-card.active .carriage-copy small{color:var(--e-muted)}.carriage-number{align-self:flex-start;margin-top:2px;color:var(--e-quiet);font-size:9px}
.carriage-actions{display:grid;grid-template-columns:28px 28px 1fr 1fr;gap:3px;flex:none;margin-top:8px;padding-top:8px;border-top:1px solid var(--e-border)}
.carriage-actions button{height:29px;display:flex;align-items:center;justify-content:center;gap:4px;padding:0 3px;border:0;border-radius:4px;background:transparent;color:var(--e-muted);font-size:9px}.carriage-actions svg{width:14px;height:14px;flex:none}.carriage-actions button:hover:not(:disabled){background:var(--e-hover);color:var(--e-text)}
.viewport-controls{position:absolute;z-index:2;top:10px;left:12px;right:100px;display:flex;flex-wrap:wrap;align-items:center;gap:6px;pointer-events:none}
.editor-mode,.viewport-scope{min-height:29px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-surface);color:var(--e-text);pointer-events:auto}
.editor-mode{padding:0 8px;font:inherit;cursor:pointer}.editor-mode:hover,.editor-mode:focus-visible{border-color:var(--e-muted)}
.viewport-scope{display:inline-flex;align-items:stretch;padding:2px;gap:2px}
.viewport-scope button{border:0;border-radius:3px;background:transparent;color:var(--e-muted);padding:0 7px;font:inherit;white-space:nowrap}
.viewport-scope button:hover,.viewport-scope button[aria-pressed=true]{background:var(--e-selected);color:var(--e-text)}
.model-warning{position:absolute;left:12px;right:12px;bottom:10px;display:flex;align-items:flex-start;gap:7px;padding:7px 9px;border:1px solid #665a42;border-radius:4px;background:#302b23ef;color:#cfba91;font-size:10px;line-height:1.5}.model-warning svg,.inline-warning svg,.compat-note svg{flex:none;margin-top:1px}
.environment-caption{position:absolute;right:12px;bottom:10px;padding:5px 8px;border-radius:3px;background:#1b1c1fcc;color:#d0d1d6;font-size:10px}.environment-caption.with-warning{bottom:65px}
.hierarchy-tabs{height:35px;flex:none;display:flex;align-items:stretch;padding:0 10px;border-bottom:1px solid var(--e-border)}
.hierarchy-tabs button{border:0;border-bottom:1px solid transparent;background:transparent;color:var(--e-quiet);padding:0 11px;font-size:12px}.hierarchy-tabs button.active{color:var(--e-text);border-bottom-color:#c2c4cb}.hierarchy-tabs button:hover{color:var(--e-text)}.tree-search{height:28px;margin:8px 10px 6px}
.hierarchy-divider{align-self:center;height:14px;width:1px;margin:0 4px;background:var(--e-border)}
.materials-list{min-height:0;overflow:auto;padding:0 10px 8px}.material-row{display:flex;align-items:center;gap:9px;padding:8px 3px;border-bottom:1px solid var(--e-border);color:var(--e-text)}.material-row>span:nth-child(2){flex:1;min-width:0}.material-row strong,.material-row small{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}.material-row strong{font-size:12px;font-weight:500}.material-row small{font-size:10px;color:var(--e-quiet);margin-top:4px}.material-swatch{width:24px;height:24px;flex:none;border:1px solid var(--e-border);border-radius:3px}
.material-row button,.layer-actions button{display:flex;align-items:center;justify-content:center;gap:4px;flex:none;min-height:27px;padding:0 7px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-raised);color:var(--e-muted);font-size:10px}.material-row button:hover,.layer-actions button:hover{background:var(--e-hover);color:var(--e-text)}.tree-empty{display:grid;place-items:center;min-height:90px;color:var(--e-quiet);font-size:12px}
.consist-panel{min-height:0;min-width:0;overflow-x:hidden;overflow-y:auto;background:var(--e-surface)}
.consist-heading{display:flex;align-items:center;flex-wrap:wrap;gap:5px}
.profile-bar{position:sticky;top:0;z-index:1;padding:6px 12px;background:var(--e-surface);border-bottom:1px solid var(--e-border)}
.consist-panel button{display:inline-flex;align-items:center;border:0;background:transparent;color:var(--e-muted);font:inherit}
.profile-bar button,.add-slot,.legacy-settings button{min-height:26px;padding:0 8px;border-radius:4px}
.profile-bar button[aria-pressed=true]{background:var(--e-selected);color:var(--e-text)}
.consist-panel button:hover:not(:disabled),.add-slot:hover{color:var(--e-text);background:var(--e-hover)}
.profile-select{border:0;border-radius:4px;padding:4px;background:var(--e-surface);color:var(--e-text);font:inherit;cursor:pointer}
.consist-items{display:flex;flex-wrap:wrap;align-items:center;padding:14px 12px;gap:14px}
.slot-row,.legacy-slot{position:relative;flex:0 0 auto;border-radius:5px;background:var(--e-bg)}
.slot-row{user-select:none;-webkit-user-select:none;touch-action:pan-y}
.slot-row+.slot-row::before,.legacy-slot+.legacy-slot::before{content:"";position:absolute;width:14px;height:1px;left:-14px;top:40%;background:var(--e-muted)}
.slot-row.selected,.legacy-slot[aria-pressed=true]{box-shadow:inset 0 0 0 1px var(--e-muted);background:var(--e-selected)}
.consist-panel .slot-select{display:grid;grid-template-columns:auto 1fr;align-items:center;gap:3px 7px;text-align:left;padding:6px 9px;width:128px;border-radius:5px;color:var(--e-text)}
.slot-select img{grid-row:1;grid-column:1/-1;width:100%;height:48px;object-fit:contain}.slot-select img.reversed{transform:scaleX(-1)}
.slot-number,.legacy-slot span{font-variant-numeric:tabular-nums;color:var(--e-quiet)}.slot-name{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.slot-menu,.add-slot{position:relative;display:inline-flex;align-items:center;justify-content:center;gap:5px;color:var(--e-muted);cursor:pointer}
.consist-panel .slot-menu{position:absolute;right:3px;top:2px;width:23px;min-height:19px;padding:0;background:var(--e-surface);border-radius:3px}
.consist-panel .add-slot{flex:none;height:40px;border:1px dashed var(--e-border)}
.consist-menu{position:fixed;inset:auto;margin:0;box-sizing:border-box;width:min(232px,calc(100vw - 16px));max-height:min(280px,70vh);overflow:auto;padding:4px;border:1px solid var(--e-border);border-radius:8px;background:var(--e-raised);color:var(--e-text);box-shadow:0 8px 28px #0008}
.consist-menu button{display:flex;align-items:center;width:100%;min-height:34px;padding:4px 7px;gap:8px;border:0;border-radius:4px;background:transparent;text-align:left;color:var(--e-text);font:inherit}
.consist-menu button:hover{background:var(--e-hover)}
.carriage-sources-menu button{min-height:28px}
.consist-menu button:focus-visible{background:var(--e-hover);outline-offset:-1px}
.slot-actions-menu{width:min(176px,calc(100vw - 16px))}
.slot-actions-menu button{min-height:30px}
.slot-actions-menu .remove-slot-action{margin-top:4px;border-top:1px solid var(--e-border);border-top-left-radius:0;border-top-right-radius:0}
.add-carriage-menu img{width:34px;height:22px;object-fit:contain}
.add-carriage-menu span{flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.consist-menu svg{flex:none;color:var(--e-muted)}
.legacy-settings{padding:8px 12px;border-bottom:1px solid var(--e-border)}.legacy-settings label{display:flex;align-items:center;gap:6px;color:var(--e-muted)}
.legacy-settings input{width:105px;padding:4px 6px;border:1px solid var(--e-border);border-radius:3px;background:var(--e-bg);color:var(--e-text);font:inherit}.legacy-settings input[type=number]{width:48px}
.consist-note,.consist-items small{margin:7px 12px;color:var(--e-quiet);font-size:11px;line-height:1.5}
@media(prefers-reduced-motion:reduce){.carriage-order-move,.consist-order-move,.carriage-order-enter-active,.carriage-order-leave-active,.consist-order-enter-active,.consist-order-leave-active{transition:none!important}}
.editor-status{position:absolute;left:0;right:0;bottom:0;height:25px;display:flex;align-items:center;gap:9px;padding:0 12px;border-top:1px solid var(--e-border);background:var(--e-surface);color:var(--e-quiet);font-size:10px}.editor-status i{width:2px;height:2px;border-radius:50%;background:var(--e-quiet)}.status-back{display:flex;align-items:center;gap:5px;margin-left:auto;padding:2px 6px;border:0;border-radius:3px;background:transparent;color:var(--e-muted);font-size:10px}.status-back:hover{background:var(--e-hover)}.status-right{display:flex;align-items:center;gap:5px;margin-left:8px}
.scene-panel,.inspector-properties{display:flex;flex-direction:column;min-height:0;overflow:hidden}.scene-panel-title{height:38px;flex:none;display:flex;align-items:center;padding:0 13px;border-bottom:1px solid var(--e-border);color:var(--e-text);font-size:12px;font-weight:600}.scene-panel-content{min-height:0;overflow:auto}.inspector-splitter{display:grid;place-items:center;touch-action:none;cursor:row-resize;background:var(--e-bg);border-top:1px solid var(--e-border);border-bottom:1px solid var(--e-border)}.inspector-splitter:hover,.inspector-splitter:focus-visible{background:var(--e-hover);outline:none}.inspector-splitter span{width:34px;height:2px;border-radius:3px;background:var(--e-quiet)}.inspector-splitter:hover span,.inspector-splitter:focus-visible span{background:var(--e-text)}.inspector-tabs{height:38px;flex:none;display:grid;grid-template-columns:repeat(4,1fr);padding:0 6px;border-bottom:1px solid var(--e-border)}
.inspector-tabs button{border:0;border-bottom:1px solid transparent;background:transparent;color:var(--e-quiet);font-size:12px}.inspector-tabs button.active{color:var(--e-text);border-bottom-color:#c2c4cb}.inspector-tabs button:hover{color:var(--e-text)}.inspector-content{min-height:0;overflow:auto;padding:0 13px 14px}
.inspector-content :deep(.inspector-section),.model-card{padding:16px 0;margin:0;border:0;border-bottom:1px solid var(--e-border);background:none}.inspector-content :deep(.inspector-section:last-child),.model-card:last-child{border-bottom:0}.inspector-content :deep(h2){margin:0 0 14px;font:600 12px var(--studio-font,'Segoe UI Variable','Segoe UI',sans-serif);color:var(--e-text)}
.inspector-content :deep(label){display:grid;grid-template-columns:95px minmax(0,1fr);align-items:center;gap:7px;margin:0 0 9px;color:var(--e-muted);font-size:12px;line-height:1.4}
.inspector-content :deep(input),.inspector-content :deep(textarea),.inspector-content :deep(select){width:100%;min-width:0;min-height:32px;padding:6px 8px;border:1px solid var(--e-border);border-radius:4px;outline:0;background:var(--e-bg);color:var(--e-text);font-size:12px;line-height:1.4}.inspector-content :deep(input:hover),.inspector-content :deep(select:hover){border-color:#45464e}.inspector-content :deep(input[readonly]){color:var(--e-muted)}.inspector-properties .color-field{grid-template-columns:95px 32px minmax(0,1fr)}.inspector-content :deep(input[type=color]){width:32px;height:28px;min-height:28px;padding:3px;cursor:pointer}.color-value{font-size:10px;color:var(--e-quiet);font-variant-numeric:tabular-nums}.inspector-content :deep(textarea){min-height:72px;resize:vertical}.inspector-content :deep(label:has(textarea)){align-items:start}
.model-offset{min-inline-size:0;margin:14px 0;padding:0;border:0}
.model-offset legend{padding:0;font-size:12px;color:var(--e-muted)}
.model-offset .field-grid{grid-template-columns:repeat(3,minmax(0,1fr));margin:6px 0 0}
.inspector-content :deep(.field-grid){display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:11px 12px;margin:14px 0}.inspector-content :deep(.field-grid label){display:flex;flex-direction:column;align-items:stretch;gap:6px;margin:0;font-size:10px;color:var(--e-muted)}
.model-card-head{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:12px}.model-card-head h2{margin:0}.model-card-head button{display:flex;align-items:center;gap:5px;padding:4px 5px;border:0;border-radius:3px;background:transparent;color:var(--e-muted);font-size:10px}.model-card-head button:hover{background:var(--e-hover);color:var(--e-text)}
.empty-slot{height:58px;display:flex;align-items:center;justify-content:center;gap:8px;border:1px dashed var(--e-border);border-radius:4px;color:var(--e-quiet);font-size:10px}.model-layer-card{padding:10px 0 0;margin-top:10px;border-top:1px solid var(--e-border)}.model-layer-card:first-of-type{margin-top:0}
.layer-title{display:flex;align-items:center;gap:7px;margin-bottom:10px;color:var(--e-quiet)}.layer-title>button{display:grid;place-items:center;flex:none;width:24px;height:28px;padding:0;border:0;border-radius:3px;background:transparent;color:var(--e-muted)}.layer-title>button:hover{background:var(--e-hover)}.layer-title>span{flex:1;min-width:0}.layer-title input{height:28px;min-height:28px;padding:3px 5px;border-color:transparent;background:transparent;font-size:12px;font-weight:500}.layer-title input:hover,.layer-title input:focus{border-color:var(--e-border);background:var(--e-bg)}.layer-title small{display:block;padding-left:5px;margin-top:2px;font-size:9px;color:var(--e-quiet)}.model-layer-card.active .layer-title{color:var(--e-text)}.model-layer-card.active .layer-title>span{box-shadow:inset 2px 0 0 #a8aab3}
.inspector-content :deep(.switch-row){min-height:34px;display:flex;align-items:center;justify-content:space-between;gap:10px;margin:0;border:0}.inspector-content :deep(.switch-row span){display:flex;align-items:center;gap:7px}.inspector-content :deep(.switch-row input[type=checkbox]){appearance:none;position:relative;flex:none;width:29px;min-height:16px;height:16px;padding:0;border:1px solid #4b4d55;border-radius:9px;background:#303138;cursor:pointer}.inspector-content :deep(.switch-row input[type=checkbox]::before){content:'';position:absolute;left:2px;top:2px;width:10px;height:10px;border-radius:50%;background:#858791;transition:transform .12s}.inspector-content :deep(.switch-row input[type=checkbox]:checked){border-color:#c1c3cb;background:#bfc1ca}.inspector-content :deep(.switch-row input[type=checkbox]:checked::before){transform:translateX(13px);background:#303138}
.inspector-properties .model-file{margin-top:8px;font-size:10px}.layer-actions{display:flex;justify-content:space-between;gap:7px;padding:6px 0 10px}.binding-row{width:100%;min-height:33px;display:flex;align-items:center;justify-content:space-between;gap:8px;padding:0;border:0;border-top:1px solid var(--e-border);background:none;color:var(--e-muted);font-size:10px;text-align:left}.binding-row:hover{color:var(--e-text)}.binding-row span:last-child{display:flex;align-items:center;gap:3px;color:var(--e-quiet)}
.inline-warning,.compat-note{display:flex;align-items:flex-start;gap:7px;margin-top:8px;padding:8px;border-radius:3px;background:#302b23;color:#c7b48c;font-size:10px;line-height:1.5}.inspector-content :deep(.inspector-hint){margin:0 0 12px;color:var(--e-quiet);font-size:12px;line-height:1.6}.editor-loading{height:400px;display:grid;place-items:center;color:var(--studio-muted,#a4a5ad);font:12px var(--studio-font,'Segoe UI Variable','Segoe UI',sans-serif)}
.inspector-content :deep(.object-name){margin-top:-6px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.inspector-content :deep(:is(button,input,select,textarea,summary):focus-visible){outline:1px solid #b8bac3;outline-offset:1px}
.inspector-content :deep(details){margin:0 0 10px}
.inspector-content :deep(summary){padding:6px 0;color:var(--e-muted);font-size:12px;cursor:pointer}
.inspector-content :deep(.inspector-action){min-height:28px;padding:4px 8px;border:1px solid var(--e-border);border-radius:4px;background:var(--e-bg);color:var(--e-muted);font:inherit;cursor:pointer}
.inspector-content :deep(.inspector-action:hover){color:var(--e-text);background:var(--e-hover)}
.inspector-content :deep(.inspector-actions){display:flex;justify-content:flex-end;margin:-3px 0 10px}
@media(max-width:1180px){.editor-toolbar{gap:7px}.tool-group{padding-right:7px}.tool-group button span{display:none}.carriage-actions button span{display:none}}
@media(max-width:950px){.editor-toolbar{padding:0 8px;gap:5px}.tool-group button{padding:0 5px}.camera-picker{max-width:112px}.camera-picker select{max-width:84px}.carriage-card{gap:7px;padding:7px 5px}.carriage-preview{width:64px}.inspector-content{padding:0 10px 12px}.inspector-content :deep(label){grid-template-columns:85px minmax(0,1fr)}.inspector-properties .color-field{grid-template-columns:85px 32px minmax(0,1fr)}}
</style>
