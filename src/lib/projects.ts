import { invoke } from '@tauri-apps/api/core'
import { open, save } from '@tauri-apps/plugin-dialog'
import { t } from '../i18n'
import { bindPreviewTextures, packMetallicRoughness } from './preview-glb'
import type { InterCarModel, Mtr4Part } from './mtr4-vehicle'
import type { DoorAnimation } from './door-preview'
import { replaceBrowserModelLayer, replacementEyeCandyModel } from './eye-candy-model'
import type { PreviewPose, PreviewPoseInput } from './preview-layer'

export interface ProjectSummary { name: string; path: string; lastOpened: number }
export interface ContentIdentity { id: string; kind: string }
export interface ContentEntry extends ContentIdentity { name: string; file: string; updatedAt: number; resources?: string[] }
export interface ProjectData { name: string; namespace: string; description: string; content: ContentEntry[]; path: string; recovered: boolean }
export type PlacementPreset = 'all' | 'first' | 'last' | 'odd' | 'even' | 'every' | 'custom'
export interface CarPlacementRule { preset: PlacementPreset; every?: number; offset: number; whitelist: string; blacklist: string }
export interface EndConfiguration { gangway: boolean; barrier: boolean }
export type TextureChannel = 'normal' | 'metalness' | 'roughness' | 'emissive' | 'occlusion' | 'labNormal' | 'labSpecular'
export interface MaterialProperties { metalness?: number | null; labReflectance?: number | null; roughness?: number | null; emissive?: [number, number, number] | null; opacity?: number | null; alphaMode?: 'OPAQUE' | 'MASK' | 'BLEND' | null; alphaCutoff?: number | null; normalScale?: number | null; doubleSided?: boolean | null; maps?: Partial<Record<TextureChannel, string>> }
export interface MaterialBinding { materialId: string; textureAssetId?: string; properties?: MaterialProperties }
export interface ModelTransform { translation: [number,number,number]; rotation: [number,number,number]; scale: [number,number,number] }
export type RenderStage = 'EXTERIOR' | 'EXTERIOR_TRANSLUCENT' | 'INTERIOR' | 'INTERIOR_TRANSLUCENT' | 'LIGHT' | 'ALWAYS_ON_LIGHT'
export interface ModelLayer { id: string; name: string; assetId: string; flipTextureV: boolean; visible: boolean; materialBindings: MaterialBinding[]; partRules: Record<string, CarPlacementRule>; hiddenParts?: string[]; transform?: ModelTransform; partTransforms?: Record<string,ModelTransform>; renderStage?: RenderStage; partRenderStages?: Record<string, RenderStage>; doorAnimations?: Record<string, DoorAnimation>; mtr4Parts?: Record<string, Mtr4Part>; gangway?: InterCarModel; barrier?: InterCarModel }
export interface CarriageDefinition { sharedId?: string; thumbnailHash?: string; thumbnailModelSignature?: string; id: string; exportId: string; name: string; length: number; width: number; modelOffset?: ModelTransform['translation']; bogie1Position: number; bogie2Position: number; couplingPadding1: number; couplingPadding2: number; end1: EndConfiguration; end2: EndConfiguration; placement: CarPlacementRule; bodyModels: ModelLayer[]; bogie1Models: ModelLayer[]; bogie2Models: ModelLayer[] }
export interface PreviewCarriage { carriageId: string; reversed: boolean }
export interface TrainDefinition { id: string; revision: number; exportId: string; name: string; description: string; color: string; tags: string[]; mtr3BaseTrainType: string; carriages: CarriageDefinition[]; previewConsist: PreviewCarriage[] }
export interface RailDefinition { id: string; revision: number; exportId: string; name: string; description: string; repeatInterval: number; models: ModelLayer[] }
export interface EyeCandyDefinition { id: string; revision: number; exportId: string; name: string; description: string; color: string; models: ModelLayer[] }
export interface SignDefinition {
  id: string; revision: number; exportId: string; name: string; textureHash: string | null
  customText: string; flipCustomText: boolean; flipTexture: boolean; small: boolean; backgroundColor: string
}
export type ModelFormat = 'obj' | 'fbx' | 'mqo' | 'bbmodel'
export interface ModelPartSummary { id: string; name: string; triangleCount: number; objGroup?: string }
export interface ModelMaterial { id: string; name: string; color: [number, number, number, number]; texture?: string; properties?: MaterialProperties }
export interface AssetDefinition { materials: ModelMaterial[]; id: string; name: string; sourceFormat: ModelFormat; sourceHash: string; documentHash: string; previewHash: string; dependencies: { name: string; hash: string; mediaType: string }[]; parts: ModelPartSummary[]; warnings: string[]; legacyUvCorrection?: boolean }
export interface ModelCatalogItem { id: string; name: string; sourceFormat: ModelFormat; partCount: number; triangleCount: number; thumbnailHash?: string; references: string[] }
export interface TextureCatalogItem { hash: string; name: string; width: number; height: number; references: string[] }
export interface AssetCatalog { models: ModelCatalogItem[]; textures: TextureCatalogItem[] }
export interface ImportAnalysis { format: ModelFormat; missingDependencies: string[]; parts: ModelPartSummary[]; warnings: string[] }
export interface ExportOptions { target: 'mtr4' | 'mtr3_nte'; minecraftVersion: string; modelFormat: 'obj' | 'mqo'; onlyVisible?: boolean; bbmodelFormat?: 'obj' | 'bbmodel'; mtr4MeshRegions?: boolean }
export interface ValidationIssue { severity: 'error' | 'warning'; message: string; content?: ContentIdentity; trainId?: string; railId?: string; signId?: string; eyeCandyId?: string; carriageId?: string; layerId?: string | null; field?: string }
export interface ExportReport { path: string; fileCount: number; warnings: ValidationIssue[] }

let browserActivePath = ''
const recentKey = 'mtr-pack-studio:recent-projects'
export const inTauri = () => '__TAURI_INTERNALS__' in window

export interface LegacyTrainPreviewRequest {
  length: number
  count: number
  carriages: { id: string; placement: CarPlacementRule; layers: Pick<ModelLayer, 'id' | 'assetId' | 'partRules'>[] }[]
  assetParts: Record<string, string[]>
}
export interface LegacyTrainSlot {
  index: number
  z: number
  carriages: { id: string; hiddenByLayer: Record<string, string[]> }[]
}
export async function getLegacyTrainSlots(request: LegacyTrainPreviewRequest): Promise<LegacyTrainSlot[]> {
  const bytes = await invoke<ArrayBuffer>('legacy_train_slots', { ...request })
  return JSON.parse(new TextDecoder().decode(bytes))
}
export async function resolvePreviewPoses(layers: PreviewPoseInput[]): Promise<PreviewPose[]> {
  try {
    return await invoke<PreviewPose[]>('resolve_preview_poses', { layers })
  } catch (cause) {
    if (cause === 'previewModelTransformInvalid') throw new Error(t('previewModelTransformInvalid'))
    throw cause
  }
}
const dataKey = (path: string) => `mtr-pack-studio:project:${path}`
const browserTextureKey = (path:string) => `${dataKey(path)}:textures`
const browserThumbnailKey = (path:string) => `${dataKey(path)}:asset-thumbnails`
function browserThumbnails(path:string):Record<string,string>{try{return JSON.parse(localStorage.getItem(browserThumbnailKey(path))||'{}') as Record<string,string>}catch{return {}}}
function browserTextures(path:string):TextureCatalogItem[]{try{return JSON.parse(localStorage.getItem(browserTextureKey(path))||'[]') as TextureCatalogItem[]}catch{return []}}

function browserProjects(): ProjectSummary[] {
  try { return (JSON.parse(localStorage.getItem(recentKey) || '[]') as ProjectSummary[]).filter(project => project.path.toLowerCase().endsWith('.mtrpack')) } catch { return [] }
}
function rememberBrowser(project: ProjectSummary) {
  localStorage.setItem(recentKey, JSON.stringify([project, ...browserProjects().filter(item => item.path !== project.path)]))
}
function ensureExtension(path: string) { return path.toLowerCase().endsWith('.mtrpack') ? path : `${path}.mtrpack` }
function fileNameFor(name: string) { return `${name.replace(/[<>:"/\\|?*\u0000-\u001f]/g, '_').replace(/[. ]+$/g, '') || t('untitledProject')}.mtrpack` }
function summaryFromData(project: ProjectData): ProjectSummary { return { name: project.name, path: project.path, lastOpened: Date.now() } }

export async function loadRecentProjects(): Promise<ProjectSummary[]> {
  return inTauri() ? invoke<ProjectSummary[]>('list_recent_projects') : browserProjects()
}

export async function chooseProjectSavePath(name: string): Promise<string | null> {
  if (!inTauri()) return `Browser Preview/${fileNameFor(name)}`
  return save({ title: t('createProjectDialog'), defaultPath: fileNameFor(name), filters: [{ name: t('projectFileType'), extensions: ['mtrpack'] }] })
}

export async function createProject(name: string, path: string): Promise<ProjectSummary> {
  const resolvedPath = ensureExtension(path)
  if (inTauri()) return summaryFromData(await invoke<ProjectData>('create_project', { path: resolvedPath, name }))
  const project: ProjectData = { name, path: resolvedPath, namespace: slug(name, 'mtr_pack'), description: '', content: [], recovered: false }
  localStorage.setItem(dataKey(resolvedPath), JSON.stringify(project))
  const summary = summaryFromData(project)
  rememberBrowser(summary)
  return summary
}

export async function openProject(path?: string): Promise<ProjectSummary | null> {
  if (inTauri()) {
    const selected = path ?? await open({ directory: false, multiple: false, title: t('openProjectDialog'), filters: [{ name: t('projectFileType'), extensions: ['mtrpack'] }] })
    return selected ? summaryFromData(await invoke<ProjectData>('open_project', { path: selected })) : null
  }
  const project = browserProjects().find(item => item.path === path)
  if (project) { const updated = { ...project, lastOpened: Date.now() }; rememberBrowser(updated); return updated }
  throw new Error(t('desktopProjectOpen'))
}

export async function removeRecentProject(path: string): Promise<void> {
  if (inTauri()) return invoke('remove_recent_project', { path })
  localStorage.setItem(recentKey, JSON.stringify(browserProjects().filter(project => project.path !== path)))
}

export async function revealProjectInFileManager(path: string): Promise<void> {
  await invoke('reveal_project_in_file_manager', { path })
}

export async function getProject(path: string): Promise<ProjectData> {
  browserActivePath = path
  if (inTauri()) {
    const project = await invoke<ProjectData | null>('get_active_project')
    if (!project) throw new Error(t('noProjectOpen'))
    return project
  }
  const stored = localStorage.getItem(dataKey(path))
  if (!stored) throw new Error(t('browserProjectMissing'))
  const project = JSON.parse(stored) as ProjectData; project.namespace ||= slug(project.name, 'mtr_pack'); return project
}

function slug(value: string, fallback: string) { return value.toLowerCase().replace(/[^a-z0-9_.-]+/g, '_').replace(/^_+|_+$/g, '') || fallback }
function emptyRule(): CarPlacementRule { return { preset: 'all', offset: 0, whitelist: '', blacklist: '' } }
function browserTrain(name: string, exportId: string): TrainDefinition {
  const id = crypto.randomUUID(); const carriageId = crypto.randomUUID()
  return { id, revision: 1, exportId, name, description: '', color: 'FFFFFF', tags: [], mtr3BaseTrainType: '', previewConsist: [{ carriageId, reversed: false }], carriages: [{ id: carriageId, exportId: 'carriage', name: 'Carriage', length: 20, width: 3, bogie1Position: 7, bogie2Position: -7, couplingPadding1: 0, couplingPadding2: 0, end1: { gangway: false, barrier: false }, end2: { gangway: false, barrier: false }, placement: emptyRule(), bodyModels: [], bogie1Models: [], bogie2Models: [] }] }
}

export async function createTrain(path: string, name: string, exportId = slug(name, 'train')): Promise<ContentEntry> {
  if (inTauri()) return invoke<ContentEntry>('create_train', { name, exportId })
  const project = await getProject(path)
  const train = browserTrain(name, exportId); const id = train.id
  const entry = { id, kind: 'train', name, file: `content/trains/${id}.json`, updatedAt: Date.now(), resources: [] }
  project.content.push(entry)
  localStorage.setItem(dataKey(path), JSON.stringify(project))
  localStorage.setItem(`${dataKey(path)}:train:${id}`, JSON.stringify(train))
  return entry
}

export async function getTrain(path: string, trainId: string): Promise<TrainDefinition> {
  if (inTauri()) return invoke<TrainDefinition>('get_train', { trainId })
  const value = localStorage.getItem(`${dataKey(path)}:train:${trainId}`)
  if (!value) throw new Error(t('browserTrainMissing'))
  const train = JSON.parse(value) as TrainDefinition
  // Retire only the two built-in browser demo IDs; imported project assets are untouched.
  let changed = false
  for (const carriage of train.carriages) {
    for (const slot of ['bodyModels', 'bogie1Models', 'bogie2Models'] as const) {
      const layers = carriage[slot].filter(layer => !['fixture-studio-train', 'fixture-studio-bogie'].includes(layer.assetId))
      if (layers.length !== carriage[slot].length) {
        carriage[slot] = layers; delete carriage.thumbnailHash; delete carriage.thumbnailModelSignature; changed = true
      }
    }
  }
  if (changed) { train.revision++; localStorage.setItem(`${dataKey(path)}:train:${trainId}`, JSON.stringify(train)) }
  return train
}

export async function updateTrain(path: string, train: TrainDefinition, expectedRevision: number): Promise<TrainDefinition> {
  if (inTauri()) return invoke<TrainDefinition>('update_train', { train, expectedRevision })
  const project = await getProject(path); const current = await getTrain(path, train.id)
  if (current.revision !== expectedRevision) throw new Error(t('trainConflict'))
  const changed = train.carriages.filter(car => car.sharedId && JSON.stringify(car) !==
    JSON.stringify(current.carriages.find(previous => previous.id === car.id)))
  if (changed.length) {
    const entries = project.content.filter(entry => entry.kind === 'train' && entry.id !== train.id)
    for (const entry of entries) {
      const key = `${dataKey(path)}:train:${entry.id}`
      const other = JSON.parse(localStorage.getItem(key)!) as TrainDefinition
      const before = JSON.stringify(other.carriages)
      other.carriages = other.carriages.map(target => {
        const source = changed.find(car => car.sharedId === (target.sharedId ?? target.id))
        if (!source) return target
        const updated = { ...source, id: target.id, exportId: target.exportId, placement: target.placement }
        const rules = new Map([...target.bodyModels, ...target.bogie1Models, ...target.bogie2Models].map(layer => [layer.id, layer.partRules]))
        for (const slot of ['bodyModels', 'bogie1Models', 'bogie2Models'] as const) {
          updated[slot] = source[slot].map(layer => ({ ...layer, partRules: rules.get(layer.id) ?? {} }))
        }
        return updated
      })
      if (JSON.stringify(other.carriages) !== before) {
        other.revision++
        localStorage.setItem(key, JSON.stringify(other))
      }
    }
  }
  const updated = { ...train, revision: expectedRevision + 1 }; const entry = project.content.find(item => item.id === train.id)
  if (entry) { entry.name = updated.name; entry.updatedAt = Date.now() }
  localStorage.setItem(dataKey(path), JSON.stringify(project)); localStorage.setItem(`${dataKey(path)}:train:${train.id}`, JSON.stringify(updated))
  return updated
}

export async function deleteTrain(path: string, trainId: string): Promise<void> {
  if (inTauri()) return invoke('delete_train', { trainId })
  const project = await getProject(path); project.content = project.content.filter(item => item.id !== trainId)
  localStorage.setItem(dataKey(path), JSON.stringify(project)); localStorage.removeItem(`${dataKey(path)}:train:${trainId}`)
}

export async function chooseModelFile(): Promise<string | null> {
  if (!inTauri()) throw new Error(t('desktopModelImport'))
  return open({ directory: false, multiple: false, title: t('importModelAsset'), filters: [{ name: t('modelFiles'), extensions: ['obj', 'fbx', 'mqo', 'bbmodel'] }] })
}

export async function chooseModelDependency(name: string): Promise<string | null> {
  if (!inTauri()) return null
  const extension = name.split('.').pop() || ''
  return open({ directory: false, multiple: false, title: `${t('locateDependency')} ${name}`, filters: extension ? [{ name, extensions: [extension] }] : undefined })
}

export async function analyzeModelImport(path: string, dependencyOverrides: Record<string, string> = {}): Promise<ImportAnalysis> {
  if (!inTauri()) throw new Error(t('desktopModelImport'))
  return invoke<ImportAnalysis>('analyze_model_import', { path, dependencyOverrides })
}

interface TrainModelEdit { train: TrainDefinition; asset: AssetDefinition; layerId: string }
type NativeModelEdit<T extends { asset: AssetDefinition }> = Omit<T, 'asset'> & {
  asset: Omit<AssetDefinition, 'materials'>
  materials: ModelMaterial[]
}
async function invokeTrainModelEdit(command: string, args: Record<string, unknown>): Promise<TrainModelEdit> {
  try {
    const { train, asset, materials, layerId } = await invoke<NativeModelEdit<TrainModelEdit>>(command, args)
    return { train, asset: { ...asset, materials }, layerId }
  } catch (cause) {
    if (cause === 'modelLayerMissing') throw new Error(t('modelLayerMissing'))
    throw cause
  }
}

export async function importModel(trainId: string, carriageId: string, slot: 'body' | 'bogie1' | 'bogie2', path: string, dependencyOverrides: Record<string, string> = {}, expectedRevision?: number, replaceLayerId?: string): Promise<TrainModelEdit> {
  if (!inTauri()) throw new Error(t('desktopModelImport'))
  return invokeTrainModelEdit('import_model', { trainId, carriageId, slot, path, dependencyOverrides, expectedRevision, replaceLayerId })
}

export async function listAssets(path = browserActivePath): Promise<AssetCatalog> {
  if (inTauri()) return invoke<AssetCatalog>('list_assets')
  const models = await Promise.all(['fixture-default-rail'].map(async id => {
    const asset = await getModelAsset(id)
    const project = await getProject(path)
    const references: string[] = []
    for(const entry of project.content.filter(item=>item.kind==='train')){
      const train = await getTrain(path,entry.id)
      for(const car of train.carriages)for(const layer of [...car.bodyModels,...car.bogie1Models,...car.bogie2Models])if(layer.assetId===id)references.push(`${train.name} / ${car.name} / ${layer.name}`)
    }
    for(const entry of project.content.filter(item=>item.kind==='rail')) { const rail=await getRail(path,entry.id); for(const layer of rail.models) if(layer.assetId===id) references.push(`${rail.name} / ${layer.name}`) }
    for(const entry of project.content.filter(item=>item.kind==='eye_candy')) { const value=await getEyeCandy(path,entry.id); for(const layer of value.models) if(layer.assetId===id) references.push(`${value.name} / ${layer.name}`) }
    return {id,name:asset.name,sourceFormat:asset.sourceFormat,partCount:asset.parts.length,triangleCount:asset.parts.reduce((total,part)=>total+part.triangleCount,0),thumbnailHash:browserThumbnails(path)[id],references}
  }))
  const textures=browserTextures(path)
  const project=await getProject(path)
  const byHash = new Map(textures.map(texture => {
    texture.references = []
    return [texture.hash, texture]
  }))
  function recordLayer(prefix: string, layer: ModelLayer) {
    const label = `${prefix} / ${layer.name}`
    const hashes = new Set([
      ...layer.materialBindings.flatMap(binding => [binding.textureAssetId, ...Object.values(binding.properties?.maps ?? {})]),
      ...(layer.gangway?.textures ?? []), ...(layer.barrier?.textures ?? []),
    ])
    for (const hash of hashes) if (hash) byHash.get(hash)?.references.push(label)
  }
  for (const entry of project.content) {
    switch (entry.kind) {
      case 'train': {
        const train = await getTrain(path, entry.id)
        for (const car of train.carriages) {
          for (const layer of [...car.bodyModels, ...car.bogie1Models, ...car.bogie2Models]) {
            recordLayer(`${train.name} / ${car.name}`, layer)
          }
        }
        break
      }
      case 'rail': {
        const rail = await getRail(path, entry.id)
        for (const layer of rail.models) recordLayer(rail.name, layer)
        break
      }
      case 'eye_candy': {
        const object = await getEyeCandy(path, entry.id)
        for (const layer of object.models) recordLayer(object.name, layer)
        break
      }
      case 'sign': {
        const sign = await getSign(path, entry.id)
        if (sign.textureHash) byHash.get(sign.textureHash)?.references.push(sign.name)
        break
      }
    }
  }
  return {models,textures}
}

export async function listModelAssets(path = browserActivePath): Promise<ModelCatalogItem[]> {
  return inTauri() ? invoke<ModelCatalogItem[]>('list_model_assets') : (await listAssets(path)).models
}

export async function importModelAsset(path: string, dependencyOverrides: Record<string,string> = {}): Promise<AssetDefinition> {
  if (!inTauri()) throw new Error(t('desktopModelImport'))
  const asset = await invoke<AssetDefinition>('import_model_asset',{path,dependencyOverrides})
  return {...asset,materials:await invoke<ModelMaterial[]>('get_model_materials',{assetId:asset.id})}
}

export async function attachModelAsset(path: string, trainId: string, carriageId: string, slot: 'body'|'bogie1'|'bogie2', assetId: string, expectedRevision: number, replaceLayerId?: string): Promise<TrainModelEdit> {
  if (inTauri()) return invokeTrainModelEdit('attach_model_asset', { trainId, carriageId, slot, assetId, expectedRevision, replaceLayerId })
  const train = await getTrain(path, trainId)
  const carriage = train.carriages.find(item => item.id === carriageId)
  if (!carriage) throw new Error(t('noCarriage'))
  const asset = await getModelAsset(assetId)
  const layers = slot === 'body' ? carriage.bodyModels : slot === 'bogie1' ? carriage.bogie1Models : carriage.bogie2Models
  const index = layers.findIndex(layer => layer.id === replaceLayerId)
  const previous = layers[index]
  if (replaceLayerId && !previous) throw new Error(t('modelLayerMissing'))
  const layer = replaceBrowserModelLayer(previous, asset)
  if (slot !== 'body') layer.doorAnimations = undefined
  if (previous) {
    layers[index] = layer
  } else {
    layers.push(layer)
  }
  return { train: await updateTrain(path, train, expectedRevision), asset, layerId: layer.id }
}

export async function renameAsset(kind:'model'|'texture',id:string,name:string):Promise<void>{
  if(inTauri())return invoke('rename_asset',{kind,id,name})
  if(kind==='model')throw new Error(t('browserDemoModels'))
  if(kind==='texture'){const items=browserTextures(browserActivePath),item=items.find(entry=>entry.hash===id);if(item){item.name=name;localStorage.setItem(browserTextureKey(browserActivePath),JSON.stringify(items))}}
}
export async function deleteAsset(kind:'model'|'texture',id:string):Promise<void>{
  if(inTauri())return invoke('delete_asset',{kind,id})
  if(kind==='model')throw new Error(t('browserDemoModels'))
  if(kind==='texture'){const items=browserTextures(browserActivePath).filter(item=>item.hash!==id);localStorage.setItem(browserTextureKey(browserActivePath),JSON.stringify(items))}
}

export async function storeAssetThumbnail(assetId:string,bytes:Uint8Array):Promise<string>{
  if(inTauri())return invoke<string>('store_asset_thumbnail',{assetId,bytes:Array.from(bytes)})
  const hash=await storeImageBytes(bytes),items=browserThumbnails(browserActivePath)
  items[assetId]=hash;localStorage.setItem(browserThumbnailKey(browserActivePath),JSON.stringify(items))
  return hash
}

export async function getModelAsset(assetId: string): Promise<AssetDefinition> {
  if (!inTauri()) { const name = assetId === 'fixture-default-rail' ? 'default-rail' : null; if (!name) throw new Error(t('missingModel')); const asset: AssetDefinition = await (await fetch(`/fixtures/${name}.json`)).json(); asset.warnings = [t('browserDemoModels')]; return asset }
  const [asset, materials] = await Promise.all([invoke<AssetDefinition>('get_model_asset', { assetId }), invoke<ModelMaterial[]>('get_model_materials', { assetId })]); return { ...asset, materials }
}

export async function getModelPreview(assetId: string, materialBindings: MaterialBinding[] = [], flipTextureV = false): Promise<ArrayBuffer> {
  if (!inTauri()) {
    await getModelAsset(assetId); const name = 'default-rail'
    const source = await (await fetch(`/fixtures/${name}.glb`)).arrayBuffer()
    const replacements: {materialId: string; bytes: ArrayBuffer; channel?: string}[] = []
    for (const binding of materialBindings) {
      if(binding.textureAssetId)replacements.push({materialId:binding.materialId,bytes:await getImageAsset(binding.textureAssetId)})
      const maps=binding.properties?.maps || {}
      for(const channel of ['normal','emissive','occlusion'] as const)if(maps[channel])replacements.push({materialId:binding.materialId,channel,bytes:await getImageAsset(maps[channel]!)})
      const metalness = binding.properties?.labReflectance == null ? maps.metalness : undefined
      if(metalness || maps.roughness) {
        const packed=await packMetallicRoughness(metalness ? await getImageAsset(metalness) : undefined,maps.roughness ? await getImageAsset(maps.roughness) : undefined)
        replacements.push({materialId:binding.materialId,channel:'metallicRoughness',bytes:packed})
      }
    }
    return bindPreviewTextures(source, replacements, materialBindings)

  }
  return invoke<ArrayBuffer>('get_model_preview', { assetId, materialBindings, flipTextureV })
}

export async function updateProjectSettings(path: string, namespace: string, description: string): Promise<ProjectData> {
  if (inTauri()) return invoke<ProjectData>('update_project_settings', { namespace, description })
  const project = await getProject(path); project.namespace = namespace; project.description = description; localStorage.setItem(dataKey(path), JSON.stringify(project)); return project
}

export async function validateExport(options: ExportOptions): Promise<ValidationIssue[]> {
  if (inTauri()) return invoke<ValidationIssue[]>('validate_export', { options })
  return [{ severity: 'warning', message: t('browserExportWarning') }]
}

export async function hasTrainBbmodels(path: string): Promise<boolean> {
  if (inTauri()) return invoke<boolean>('has_train_bbmodels')
  const project = await getProject(path)
  const referenced = new Set<string>()
  for (const entry of project.content.filter(item => item.kind === 'train')) {
    const train = await getTrain(path, entry.id)
    for (const carriage of train.carriages) for (const layer of [...carriage.bodyModels, ...carriage.bogie1Models, ...carriage.bogie2Models]) referenced.add(layer.assetId)
  }
  return (await listModelAssets(path)).some(asset => referenced.has(asset.id) && asset.sourceFormat === 'bbmodel')
}

export async function chooseExportPath(projectName: string, target: ExportOptions['target']): Promise<string | null> {
  if (!inTauri()) return null
  const suffix = target === 'mtr4' ? 'MTR4' : 'MTR3-NTE'
  return save({ title: t('exportDialogTitle'), defaultPath: `${projectName.replace(/[<>:"/\\|?*\u0000-\u001f]/g, '_')} ${suffix}.zip`, filters: [{ name: t('resourcePack'), extensions: ['zip'] }] })
}

export async function exportResourcePack(path: string, options: ExportOptions): Promise<ExportReport> {
  if (!inTauri()) throw new Error(t('desktopPackExport'))
  return invoke<ExportReport>('export_resource_pack', { path, options })
}

export async function saveProject(): Promise<void> {
  if (inTauri()) await invoke('save_project')
}

export async function closeProject(): Promise<void> {
  if (inTauri()) await invoke('close_project')
}

export async function takePendingProjectPath(): Promise<string | null> {
  return inTauri() ? invoke<string | null>('take_pending_project_path') : null
}

export async function getProjectCover(path: string): Promise<ArrayBuffer | null> {
  if (inTauri()) return invoke<ArrayBuffer>('get_project_cover', { path })
  const value = localStorage.getItem(`${dataKey(path)}:cover`)
  return value ? (await fetch(value)).arrayBuffer() : null
}
export async function setProjectCover(path: string, file: File | null): Promise<void> {
  if (file && file.size > 32 * 1024 * 1024) throw new Error(t('imageTooLarge'))
  let bytes: ArrayBuffer | null = null
  if (file) {
    const bitmap = await createImageBitmap(file)
    const canvas = document.createElement('canvas'); const ratio = Math.min(1, 512 / Math.max(bitmap.width, bitmap.height))
    canvas.width = Math.max(1, Math.round(bitmap.width * ratio)); canvas.height = Math.max(1, Math.round(bitmap.height * ratio))
    canvas.getContext('2d')!.drawImage(bitmap, 0, 0, canvas.width, canvas.height); bitmap.close()
    const blob = await new Promise<Blob>((resolve, reject) => canvas.toBlob(blob => blob ? resolve(blob) : reject(new Error(t('imageReadFailed'))), 'image/png'))
    bytes = await blob.arrayBuffer()
    if (!inTauri()) localStorage.setItem(`${dataKey(path)}:cover`, canvas.toDataURL('image/png'))
  }
  if (inTauri()) await invoke('set_project_cover', { bytes: bytes ? Array.from(new Uint8Array(bytes)) : null })
  else if (!file) localStorage.removeItem(`${dataKey(path)}:cover`)
}

export async function chooseTextureFile(): Promise<string | null> {
  if (!inTauri()) {
    const file = await new Promise<File | null>(resolve => { const input = document.createElement('input'); input.type = 'file'; input.accept = 'image/png,image/jpeg,image/webp'; input.onchange = () => resolve(input.files?.[0] || null); input.oncancel = () => resolve(null); input.click() })
    if (!file) return null
    if (file.size > 32*1024*1024) throw new Error(t('imageTooLarge'))
    const bitmap = await createImageBitmap(file); const canvas = document.createElement('canvas'); canvas.width = bitmap.width; canvas.height = bitmap.height
    canvas.getContext('2d')!.drawImage(bitmap,0,0); bitmap.close()
    const blob = await new Promise<Blob>((resolve,reject) => canvas.toBlob(value => value ? resolve(value) : reject(new Error(t('imageReadFailed'))),'image/png'))
    const hash=await storeImageBytes(new Uint8Array(await blob.arrayBuffer()))
    const items=browserTextures(browserActivePath);if(!items.some(item=>item.hash===hash)){items.push({hash,name:file.name,width:canvas.width,height:canvas.height,references:[]});localStorage.setItem(browserTextureKey(browserActivePath),JSON.stringify(items))}
    return `preview-image:${hash}`
  }
  return open({ directory: false, multiple: false, title: t('chooseTexture'), filters: [{ name: t('imageFiles'), extensions: ['png','jpg','jpeg','webp'] }] })
}
export async function importTextureFile(path: string): Promise<string> {
  if (!inTauri() && path.startsWith('preview-image:')) return path.slice('preview-image:'.length)
  return invoke<string>('import_texture_file', { path })
}
export async function storeImageBytes(bytes: Uint8Array): Promise<string> {
  if (!inTauri()) {
    const hash = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', new Uint8Array(bytes)))).map(v => v.toString(16).padStart(2, '0')).join('')
    const data = await new Promise<string>(resolve => { const reader = new FileReader(); reader.onload = () => resolve(String(reader.result)); reader.readAsDataURL(new Blob([new Uint8Array(bytes)], { type: 'image/png' })) })
    localStorage.setItem(`mtr-pack-studio:image:${hash}`, data); return hash
  }
  return invoke<string>('store_image_bytes', { bytes: Array.from(bytes) })
}
export async function getImageAsset(hash: string): Promise<ArrayBuffer> {
  if (inTauri()) return invoke<ArrayBuffer>('get_image_asset', { hash })
  const data = localStorage.getItem(`mtr-pack-studio:image:${hash}`); if (!data) throw new Error(t('imageReadFailed'))
  return (await fetch(data)).arrayBuffer()
}

export async function getTextureThumbnail(hash: string, width: number, height: number): Promise<Blob> {
  if (inTauri()) return new Blob([await invoke<ArrayBuffer>('get_texture_thumbnail', { hash })], { type: 'image/png' })
  const source = new Blob([await getImageAsset(hash)], { type: 'image/png' })
  const scale = 256 / Math.max(width, height)
  if (scale >= 1) return source
  const bitmap = await createImageBitmap(source, {
    resizeWidth: Math.max(1, Math.round(width * scale)),
    resizeHeight: Math.max(1, Math.round(height * scale)),
    resizeQuality: 'high',
  })
  try {
    const canvas = document.createElement('canvas')
    canvas.width = bitmap.width
    canvas.height = bitmap.height
    const context = canvas.getContext('2d')
    if (!context) throw new Error(t('imageReadFailed'))
    context.drawImage(bitmap, 0, 0)
    return await new Promise((resolve, reject) => canvas.toBlob(blob => blob ? resolve(blob) : reject(new Error(t('imageReadFailed'))), 'image/png'))
  } finally { bitmap.close() }
}

export async function createRail(path: string, name: string): Promise<ContentEntry> {
  const exportId = slug(name, 'rail')
  if (inTauri()) return invoke('create_rail', { name, exportId })
  const project = await getProject(path)
  for (const entry of project.content.filter(item => item.kind === 'rail')) {
    const rail = await getRail(path, entry.id)
    if (rail.name.toLowerCase() === name.toLowerCase() || rail.exportId === exportId) throw new Error(t('railDuplicate'))
  }
  const rail: RailDefinition = { id: crypto.randomUUID(), revision: 1, name, exportId, description: '', repeatInterval: .6, models: [] }
  const entry: ContentEntry = { id: rail.id, kind: 'rail', name, file: `content/rails/${rail.id}.json`, updatedAt: Date.now() }
  project.content.push(entry)
  localStorage.setItem(`${dataKey(path)}:rail:${rail.id}`, JSON.stringify(rail))
  localStorage.setItem(dataKey(path), JSON.stringify(project))
  return entry
}
export async function getRail(path: string, railId: string): Promise<RailDefinition> {
  if (inTauri()) return invoke('get_rail', { railId })
  const value = localStorage.getItem(`${dataKey(path)}:rail:${railId}`)
  if (!value) throw new Error(t('railMissing'))
  return JSON.parse(value)
}
export async function updateRail(path: string, rail: RailDefinition, expectedRevision: number): Promise<RailDefinition> {
  if (inTauri()) return invoke('update_rail', { rail, expectedRevision })
  if (!rail.name.trim() || !/^[a-z0-9_.-]{1,80}$/.test(rail.exportId) || !Number.isFinite(rail.repeatInterval) || rail.repeatInterval <= 0 || rail.repeatInterval > 100) throw new Error(t('railInvalid'))
  const current = await getRail(path, rail.id)
  if (current.revision !== expectedRevision) throw new Error(t('railConflict'))
  const project = await getProject(path)
  for (const entry of project.content.filter(item => item.kind === 'rail' && item.id !== rail.id)) {
    const other = await getRail(path, entry.id)
    if (other.name.toLowerCase() === rail.name.toLowerCase() || other.exportId === rail.exportId) throw new Error(t('railDuplicate'))
  }
  const updated = { ...rail, revision: expectedRevision + 1 }
  const entry = project.content.find(item => item.id === rail.id)
  if (entry) { entry.name = updated.name; entry.updatedAt = Date.now() }
  localStorage.setItem(`${dataKey(path)}:rail:${rail.id}`, JSON.stringify(updated))
  localStorage.setItem(dataKey(path), JSON.stringify(project))
  return updated
}
export async function deleteRail(path: string, railId: string): Promise<void> {
  if (inTauri()) return invoke('delete_rail', { railId })
  const project = await getProject(path)
  project.content = project.content.filter(item => item.id !== railId)
  localStorage.setItem(dataKey(path), JSON.stringify(project))
  localStorage.removeItem(`${dataKey(path)}:rail:${railId}`)
}
export async function importRailModel(projectPath: string, railId: string, path: string | null, dependencyOverrides: Record<string,string>, expectedRevision: number): Promise<{ rail: RailDefinition; asset: AssetDefinition }> {
  if (inTauri()) {
    const result = await invoke<{rail: RailDefinition; asset: AssetDefinition}>(path === null ? 'import_default_rail_model' : 'import_rail_model', { railId, path, dependencyOverrides, expectedRevision })
    result.asset = await getModelAsset(result.asset.id)
    return result
  }
  const asset = await getModelAsset('fixture-default-rail')
  const rail = await getRail(projectPath, railId)
  rail.models.push({ id: crypto.randomUUID(), name: asset.name, assetId: asset.id, visible: true, flipTextureV: false, materialBindings: [], partRules: {} })
  return { rail: await updateRail(projectPath, rail, expectedRevision), asset }
}

const signKey = (path: string, id: string) => `${dataKey(path)}:sign:${id}`

export async function createSign(path: string, name: string): Promise<ContentEntry> {
  const base = slug(name, 'sign')
  if (inTauri()) return invoke('create_sign', { name, exportId: base })
  const project = await getProject(path)
  const signs = await Promise.all(project.content.filter(entry => entry.kind === 'sign').map(entry => getSign(path, entry.id)))
  let exportId = base
  for (let suffix = 2; signs.some(sign => sign.exportId === exportId); suffix++) exportId = `${base}_${suffix}`
  const sign: SignDefinition = {
    id: crypto.randomUUID(), revision: 1, name, exportId, textureHash: null,
    customText: '', flipCustomText: false, flipTexture: false, small: false, backgroundColor: '',
  }
  const entry = { id: sign.id, kind: 'sign', name, file: `content/signs/${sign.id}.json`, updatedAt: Date.now() }
  project.content.push(entry)
  localStorage.setItem(signKey(path, sign.id), JSON.stringify(sign))
  localStorage.setItem(dataKey(path), JSON.stringify(project))
  return entry
}

export async function getSign(path: string, signId: string): Promise<SignDefinition> {
  if (inTauri()) return invoke('get_sign', { signId })
  const value = localStorage.getItem(signKey(path, signId))
  if (!value) throw new Error(t('signMissing'))
  return JSON.parse(value)
}

export async function updateSign(path: string, sign: SignDefinition, expectedRevision: number): Promise<SignDefinition> {
  if (inTauri()) return invoke('update_sign', { sign, expectedRevision })
  const current = await getSign(path, sign.id)
  if (current.revision !== expectedRevision) throw new Error(t('signConflict'))
  if (!sign.name.trim() || !/^[a-z0-9_.-]{1,80}$/.test(sign.exportId)) throw new Error(t('signInvalid'))
  const project = await getProject(path)
  const others = await Promise.all(project.content.filter(entry => entry.kind === 'sign' && entry.id !== sign.id).map(entry => getSign(path, entry.id)))
  if (others.some(other => other.exportId === sign.exportId)) throw new Error(t('signDuplicate'))
  const updated = { ...sign, revision: expectedRevision + 1 }
  const entry = project.content.find(item => item.id === sign.id)
  if (entry) { entry.name = updated.name; entry.updatedAt = Date.now() }
  localStorage.setItem(signKey(path, sign.id), JSON.stringify(updated))
  localStorage.setItem(dataKey(path), JSON.stringify(project))
  return updated
}

export async function deleteSign(path: string, signId: string): Promise<void> {
  if (inTauri()) return invoke('delete_sign', { signId })
  const project = await getProject(path)
  project.content = project.content.filter(entry => entry.id !== signId)
  localStorage.setItem(dataKey(path), JSON.stringify(project))
  localStorage.removeItem(signKey(path, signId))
}

export async function createEyeCandy(path: string, name: string): Promise<ContentEntry> {
  const exportId = slug(name, 'eye_candy')
  if (inTauri()) return invoke('create_eye_candy', { name, exportId })
  const project = await getProject(path)
  for (const entry of project.content.filter(item => item.kind === 'eye_candy')) {
    const eyeCandy = await getEyeCandy(path, entry.id)
    if (eyeCandy.name.toLowerCase() === name.toLowerCase() || eyeCandy.exportId === exportId) throw new Error(t('eyeCandyDuplicate'))
  }
  const eyeCandy: EyeCandyDefinition = { id: crypto.randomUUID(), revision: 1, name, exportId, description: '', color: 'FFFFFF', models: [] }
  const entry: ContentEntry = { id: eyeCandy.id, kind: 'eye_candy', name, file: `content/eye_candy/${eyeCandy.id}.json`, updatedAt: Date.now() }
  project.content.push(entry)
  localStorage.setItem(`${dataKey(path)}:eyeCandy:${eyeCandy.id}`, JSON.stringify(eyeCandy))
  localStorage.setItem(dataKey(path), JSON.stringify(project))
  return entry
}
export async function getEyeCandy(path: string, eyeCandyId: string): Promise<EyeCandyDefinition> {
  if (inTauri()) return invoke('get_eye_candy', { eyeCandyId })
  const value = localStorage.getItem(`${dataKey(path)}:eyeCandy:${eyeCandyId}`)
  if (!value) throw new Error(t('eyeCandyMissing'))
  return JSON.parse(value)
}
export async function updateEyeCandy(path: string, eyeCandy: EyeCandyDefinition, expectedRevision: number): Promise<EyeCandyDefinition> {
  if (eyeCandy.models.length > 1) throw new Error(t('eyeCandySingleModel'))
  if (inTauri()) return invoke('update_eye_candy', { eyeCandy, expectedRevision })
  if (!eyeCandy.name.trim() || !/^[a-z0-9_.-]{1,80}$/.test(eyeCandy.exportId) || !/^[a-fA-F0-9]{6}$/.test(eyeCandy.color)) throw new Error(t('eyeCandyInvalid'))
  for (const layer of eyeCandy.models) {
    if (Object.keys(layer.partRules).length) throw new Error(t('eyeCandyInvalid'))
    for (const transform of [layer.transform, ...Object.values(layer.partTransforms || {})]) {
      if (transform && ([...transform.translation, ...transform.rotation, ...transform.scale].some(value => !Number.isFinite(value)) || transform.scale.some(value => value <= 0))) throw new Error(t('eyeCandyInvalid'))
    }
  }
  const current = await getEyeCandy(path, eyeCandy.id)
  if (current.revision !== expectedRevision) throw new Error(t('eyeCandyConflict'))
  const project = await getProject(path)
  for (const entry of project.content.filter(item => item.kind === 'eye_candy' && item.id !== eyeCandy.id)) {
    const other = await getEyeCandy(path, entry.id)
    if (other.name.toLowerCase() === eyeCandy.name.toLowerCase() || other.exportId === eyeCandy.exportId) throw new Error(t('eyeCandyDuplicate'))
  }
  const updated = { ...eyeCandy, revision: expectedRevision + 1 }
  const entry = project.content.find(item => item.id === eyeCandy.id)
  if (entry) { entry.name = updated.name; entry.updatedAt = Date.now() }
  localStorage.setItem(`${dataKey(path)}:eyeCandy:${eyeCandy.id}`, JSON.stringify(updated))
  localStorage.setItem(dataKey(path), JSON.stringify(project))
  return updated
}
export async function deleteEyeCandy(path: string, eyeCandyId: string): Promise<void> {
  if (inTauri()) return invoke('delete_eye_candy', { eyeCandyId })
  const project = await getProject(path)
  project.content = project.content.filter(item => item.id !== eyeCandyId)
  localStorage.setItem(dataKey(path), JSON.stringify(project))
  localStorage.removeItem(`${dataKey(path)}:eyeCandy:${eyeCandyId}`)
}
interface EyeCandyModelEdit { eyeCandy: EyeCandyDefinition; asset: AssetDefinition }
async function invokeEyeCandyModelEdit(command: string, args: Record<string, unknown>): Promise<EyeCandyModelEdit> {
  const { eyeCandy, asset, materials } = await invoke<NativeModelEdit<EyeCandyModelEdit>>(command, args)
  return { eyeCandy, asset: { ...asset, materials } }
}
export async function importEyeCandyModel(eyeCandyId: string, path: string, dependencyOverrides: Record<string,string>, expectedRevision: number): Promise<EyeCandyModelEdit> {
  if (!inTauri()) throw new Error(t('desktopModelImport'))
  return invokeEyeCandyModelEdit('import_eye_candy_model', { eyeCandyId, path, dependencyOverrides, expectedRevision })
}
export async function attachEyeCandyModel(path: string, eyeCandyId: string, assetId: string, expectedRevision: number): Promise<EyeCandyModelEdit> {
  if (inTauri()) return invokeEyeCandyModelEdit('attach_eye_candy_model', { eyeCandyId, assetId, expectedRevision })
  const eyeCandy = await getEyeCandy(path, eyeCandyId)
  const asset = await getModelAsset(assetId)
  eyeCandy.models = [replacementEyeCandyModel(eyeCandy, asset)]
  return { eyeCandy: await updateEyeCandy(path, eyeCandy, expectedRevision), asset }
}
