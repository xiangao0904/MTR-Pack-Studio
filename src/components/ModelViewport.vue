<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import * as THREE from 'three'
import { disposeRepeatedRails, loadPreviewRail, railSegmentPositions, repeatRailModel } from '../lib/preview-rails'
import { builtInRailInterval, type BuiltInRailId } from '../lib/rail-preview-options'
import { wireframeOpacity } from '../lib/wireframe-visibility'
import { PreviewRenderer, filterModelTextures, prepareMaterialTextures } from '../lib/preview-renderer'
import { PreviewEnvironment, type PreviewLightingMood } from '../lib/preview-environment'
import type { PreviewRenderMode, ViewportSettings } from '../lib/viewport-settings'
import { PreviewEnvironmentMap } from '../lib/preview-environment-map'
import { minecraftAtmosphere } from '../lib/minecraft-sky'
import { defaultViewportSettings, normalizeViewportSettings } from '../lib/viewport-settings'
import { mouseControlMode } from '../lib/mouse-control-settings'
import { autoCameraMotionBlur } from '../lib/camera-motion-settings'
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js'
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js'
import { getModelPreview, getModelAsset, inTauri, resolvePreviewPoses, type RailDefinition, type MaterialBinding, type MaterialProperties, type ModelTransform, type RenderStage } from '../lib/projects'
import { t } from '../i18n'
import { DEFAULT_LAB_F0, labSpecularFactor, MAX_LAB_DIELECTRIC } from '../lib/lab-pbr'
import { needsThumbnail } from '../lib/thumbnail-refresh'
import { PreviewModelCache } from '../lib/preview-model-cache'
import type { DoorPreviewOffset } from '../lib/door-preview'
import { specialPartInstances, specialPartStyles } from '../lib/mtr4-vehicle'
import type { ModelPose, PreviewLayer, PreviewPose, PreviewPoseInput } from '../lib/preview-layer'
export type { PreviewLayer } from '../lib/preview-layer'

export interface PreviewGuide { key: string; length: number; width: number; z: number; reversed: boolean }
const props = withDefaults(defineProps<{ assets: PreviewLayer[]; guides: PreviewGuide[]; showCarriageFootprint?: boolean; showSpecialParts?: boolean; selectedPartIds?: string[]; selectedLayer?: string; groundHeight?: number; previewRail?: RailDefinition; builtInRailId?: BuiltInRailId; showRails?: boolean; showGrid?: boolean; wireframe?: boolean; vehicleLightsOn?: boolean; thumbnailCarriageId?: string; thumbnailModelSignature?: string; thumbnailSavedSignature?: string; renderMode?: PreviewRenderMode; settings?: ViewportSettings; cameraView?: 'perspective' | 'front' | 'back' | 'left' | 'right' | 'top'; selectedInstanceKey?: string; doorOffsets?: DoorPreviewOffset[] }>(), { builtInRailId: '', showCarriageFootprint: true, showRails: false, showGrid: true, wireframe: false, vehicleLightsOn: true, renderMode: 'studio' })
const emit = defineEmits<{ select: [selection: { partId: string; layerId: string; carriageId: string; instanceKey?: string }]; clearSelection: []; error: [message: string]; thumbnail: [carriageId: string, signature: string, bytes: Uint8Array]; progress: [completed: number, total: number]; ready: [] }>()
const host = ref<HTMLDivElement>()
const nativePreview = inTauri()
const modeTransitionKey = ref(0)
const orientationAxes = ref([{name:'X',color:'#ed777c',x:28,y:0},{name:'Y',color:'#87dca3',x:0,y:-28},{name:'Z',color:'#80b6f1',x:-20,y:18}])
const lastOrientation = new THREE.Quaternion(0,0,0,0)
function updateOrientation() {
  if (!camera || lastOrientation.equals(camera.quaternion)) return
  lastOrientation.copy(camera.quaternion)
  const inverse = camera.quaternion.clone().invert()
  orientationAxes.value = [new THREE.Vector3(1,0,0),new THREE.Vector3(0,1,0),new THREE.Vector3(0,0,1)].map((axis,index) => {
    axis.applyQuaternion(inverse)
    return {name:['X','Y','Z'][index]!,color:['#ed777c','#87dca3','#80b6f1'][index]!,x:axis.x*28,y:-axis.y*28}
  })
}
let renderer: THREE.WebGLRenderer | undefined
let pipeline: PreviewRenderer | undefined
let scene: THREE.Scene | undefined
let camera: THREE.PerspectiveCamera | THREE.OrthographicCamera | undefined
let environment: PreviewEnvironment | undefined
let environmentMap: PreviewEnvironmentMap | undefined
let skyTimer: number | undefined
let activeSettings: ViewportSettings | undefined
let orthoHeight = 20
let perspectivePose: {position: THREE.Vector3; target: THREE.Vector3; zoom: number} | undefined
let controls: OrbitControls | undefined
let resize: ResizeObserver | undefined
let frame: number | undefined
let previousOrbitFrameTime: number | undefined
let orbitSettling = false
const orbitDamping = 0.05
const previewRoot = new THREE.Group()
const specialPartOverlay = new THREE.Group()
const specialPartMaterials = new Map<string, THREE.MeshBasicMaterial>()
let railSource: THREE.Group | undefined
let railSourceKey = ''
let railGeneration = 0
let rails: THREE.Group | undefined
let railCoverageKey = ''
let content: THREE.Group | undefined
let guides: THREE.Group | undefined
let selection: THREE.Box3Helper | undefined
let grid: THREE.GridHelper | undefined
let generation = 0
let disposed = false
let hasFramedContent = false
let activeContentSignature = ''
let minecraftFramed = false
let cameraTween: {start: number; fromPosition: THREE.Vector3; toPosition: THREE.Vector3; fromTarget: THREE.Vector3; toTarget: THREE.Vector3; fromHeight: number; toHeight: number; duration?: number; carriagePan?: boolean; lastFrame?: number} | undefined
let lightingTween: {start: number; from: PreviewLightingMood; to: PreviewLightingMood} | undefined
function requestRender() {
  if (disposed || !pipeline || frame !== undefined) return
  frame = requestAnimationFrame(renderFrame)
}

function onOrbitChange() {
  orbitSettling = true
  requestRender()
}

function renderFrame(now: number) {
  const activeCamera = camera
  if (disposed || !activeCamera) { frame = undefined; return }

  pipeline?.setCameraMotion()
  advanceCameraTween(now)
  if (lightingTween && environment) {
    const { start, from, to } = lightingTween
    const progress = Math.min(1, (now - start) / 260)
    environment.blendLighting(from, to, 1 - Math.pow(1 - progress, 3))
    if (progress === 1) lightingTween = undefined
  }
  // Scene-only redraws should not advance damping left over from an earlier drag.
  if (controls && orbitSettling && !cameraTween) {
    // Keep the damping duration consistent when the renderer misses frames.
    const elapsed = previousOrbitFrameTime === undefined ? 1000 / 60 : Math.min(200, now - previousOrbitFrameTime)
    controls.dampingFactor = 1 - Math.pow(1 - orbitDamping, elapsed * 60 / 1000)
    orbitSettling = controls.update()
    controls.dampingFactor = orbitDamping
    previousOrbitFrameTime = orbitSettling ? now : undefined
  }
  updateOrientation()
  updateAdaptiveWireframe()
  frame = undefined
  pipeline?.render()
  if (orbitSettling || cameraTween || lightingTween) requestRender()
}

function stopRendering() {
  if (frame !== undefined) cancelAnimationFrame(frame)
  frame = undefined
  previousOrbitFrameTime = undefined
}

const reducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches
let pointerStart = new THREE.Vector2()
// This budget covers parsed buffers and decoded images. The active scene may exceed it.
const parsedCache = new PreviewModelCache<THREE.Group>(16, 128 * 1024 * 1024, disposeObject)
const contentCache = new Map<string, THREE.Group>()
const loadingContent = new Set<THREE.Group>()
const contentModels = new WeakMap<THREE.Group, Map<string, ReturnType<typeof parsedCache.acquire>>>()
const ownedGeometries = new WeakSet<THREE.BufferGeometry>()
const ownedMaterials = new WeakSet<THREE.Material>()
let thumbnailTimer: number | undefined

function textureBindings(bindings: MaterialBinding[]): MaterialBinding[] {
  return bindings.flatMap(binding => {
    const { maps, labReflectance } = binding.properties ?? {}
    if (!binding.textureAssetId && !Object.keys(maps ?? {}).length && labReflectance == null) return []
    return [{
      materialId: binding.materialId,
      textureAssetId: binding.textureAssetId,
      // Reuse the same physical material while the dielectric slider changes its F0.
      properties: { maps, labReflectance: labReflectance != null && labReflectance <= MAX_LAB_DIELECTRIC ? DEFAULT_LAB_F0 : labReflectance },
    }]
  })
}
function contentSignature() {
  return JSON.stringify([props.assets.map(({ specialParts, nativePartModel, ...asset }) => ({
    ...asset, bindings: textureBindings(asset.bindings),
  })), props.vehicleLightsOn])
}
function scalarSignature() {
  return JSON.stringify(props.assets.map(asset=>[asset.key,asset.bindings.map(binding=>[binding.materialId,{
    metalness:binding.properties?.metalness,labReflectance:binding.properties?.labReflectance,roughness:binding.properties?.roughness,emissive:binding.properties?.emissive,
    opacity:binding.properties?.opacity,alphaMode:binding.properties?.alphaMode,alphaCutoff:binding.properties?.alphaCutoff,
    normalScale:binding.properties?.normalScale,doubleSided:binding.properties?.doubleSided,
  }])]))
}
type MaterialBase = {metalness:number;roughness:number;emissive:[number,number,number];opacity:number;transparent:boolean;stageTransparent:boolean;alphaTest:number;depthWrite:boolean;side:THREE.Side;normalScale:[number,number]}
function translucentStage(stage: RenderStage) {
  return stage === 'EXTERIOR_TRANSLUCENT' || stage === 'INTERIOR_TRANSLUCENT' || stage === 'ALWAYS_ON_LIGHT'
}
function rememberMaterialBase(material:THREE.MeshStandardMaterial,stage:RenderStage) {
  material.userData.previewBase={metalness:material.metalness,roughness:material.roughness,emissive:[material.emissive.r,material.emissive.g,material.emissive.b],opacity:material.opacity,transparent:material.transparent,stageTransparent:translucentStage(stage),alphaTest:material.alphaTest,depthWrite:material.depthWrite,side:material.side,normalScale:[material.normalScale.x,material.normalScale.y]} satisfies MaterialBase
}
function applyMaterialOverrides() {
  const layers=new Map(props.assets.map(asset=>[asset.key,asset]))
  content?.traverse(object=>{
    if(!(object instanceof THREE.Mesh))return
    const asset=layers.get(object.userData.instanceKey)
    if(!asset)return
    for(const material of Array.isArray(object.material)?object.material:[object.material]){
      if(!(material instanceof THREE.MeshStandardMaterial))continue
      const base=material.userData.previewBase as MaterialBase|undefined
      if(!base)continue
      const properties:MaterialProperties|undefined=asset.bindings.find(binding=>binding.materialId===material.userData.materialId)?.properties
      const { labSpecular, labNormal, labReflectance } = material.userData
      material.metalness=labSpecular||labReflectance?base.metalness:properties?.metalness??base.metalness
      material.roughness=labSpecular?base.roughness:properties?.roughness??base.roughness
      const green = properties?.labReflectance
      if (labReflectance && !labSpecular && green != null && green <= MAX_LAB_DIELECTRIC && material instanceof THREE.MeshPhysicalMaterial) {
        material.specularColor.setScalar(labSpecularFactor(green))
      }
      material.opacity=properties?.opacity??base.opacity
      const emission=labSpecular?base.emissive:properties?.emissive??base.emissive
      material.emissive.setRGB(emission[0],emission[1],emission[2])
      const normalScale=labNormal?undefined:properties?.normalScale
      material.normalScale.set(normalScale??base.normalScale[0],normalScale??base.normalScale[1])
      const mode=properties?.alphaMode
      const transparent=base.stageTransparent||(mode==='BLEND')||(!mode&&(base.transparent||material.opacity<1))
      const alphaTest=mode==='MASK'||(!mode&&base.alphaTest>0)?(properties?.alphaCutoff??(base.alphaTest||0.1)):mode==='OPAQUE'||mode==='BLEND'?0:base.alphaTest
      const side=properties?.doubleSided==null?base.side:properties.doubleSided?THREE.DoubleSide:THREE.FrontSide
      if(material.transparent!==transparent||material.alphaTest!==alphaTest||material.side!==side)material.needsUpdate=true
      material.transparent=transparent;material.alphaTest=alphaTest;material.side=side
      material.depthWrite=transparent?false:base.depthWrite
      wireframeBase.set(material,{opacity:material.opacity,transparent:material.transparent,depthWrite:material.depthWrite})
    }
  })
  applyWireframeMaterials()
}

function disposeCachedContent(root: THREE.Group) {
  const materials = new Set<THREE.Material>()
  const geometries = new Set<THREE.BufferGeometry>()
  root.traverse(object => {
    if (!(object instanceof THREE.Mesh)) return
    if (ownedGeometries.has(object.geometry)) geometries.add(object.geometry)
    for (const material of Array.isArray(object.material) ? object.material : [object.material]) {
      if (ownedMaterials.has(material)) materials.add(material)
    }
  })
  materials.forEach(material => material.dispose())
  geometries.forEach(geometry => geometry.dispose())
  for (const model of contentModels.get(root)?.values() ?? []) model.release()
  contentModels.delete(root)
  root.clear()
}

function objectResources(root: THREE.Object3D) {
  const geometries = new Set<THREE.BufferGeometry>()
  const materials = new Set<THREE.Material>()
  const textures = new Set<THREE.Texture>()
  root.traverse(object => {
    if (object instanceof THREE.Mesh || object instanceof THREE.LineSegments || object instanceof THREE.Line) {
      geometries.add(object.geometry)
      for (const material of Array.isArray(object.material) ? object.material : [object.material]) {
        materials.add(material)
        for (const value of Object.values(material)) if (value instanceof THREE.Texture) textures.add(value)
      }
    }
  })
  return { geometries, materials, textures }
}

function disposeObject(root: THREE.Object3D) {
  const { geometries, materials, textures } = objectResources(root)
  const bitmaps = new Set<ImageBitmap>()
  geometries.forEach(geometry => geometry.dispose())
  materials.forEach(material => material.dispose())
  for (const texture of textures) {
    if (typeof ImageBitmap !== 'undefined' && texture.image instanceof ImageBitmap) bitmaps.add(texture.image)
    texture.dispose()
  }
  bitmaps.forEach(bitmap => bitmap.close())
}

function previewBytes(model: THREE.Group) {
  const { geometries, textures } = objectResources(model)
  const buffers = new Set<ArrayBufferLike>()
  const images = new Set<{ width: number; height: number }>()
  for (const geometry of geometries) {
    for (const attribute of Object.values(geometry.attributes)) {
      buffers.add(attribute instanceof THREE.InterleavedBufferAttribute ? attribute.data.array.buffer : attribute.array.buffer)
    }
    if (geometry.index) buffers.add(geometry.index.array.buffer)
  }
  for (const texture of textures) {
    const image = texture.image as { width?: number; height?: number } | undefined
    if (image?.width && image.height) images.add(image as { width: number; height: number })
  }
  let bytes = 0
  for (const buffer of buffers) bytes += buffer.byteLength
  for (const image of images) bytes += image.width * image.height * 4
  return bytes
}

function disposePreviewCache() {
  if (content) previewRoot.remove(content)
  const groups = new Set([...contentCache.values(), ...loadingContent])
  if (content) groups.add(content)
  parsedCache.close()
  for (const group of groups) disposeCachedContent(group)
  contentCache.clear()
  loadingContent.clear()
  content = undefined
}

function releaseSupersededContent(current: THREE.Group) {
  for (const group of loadingContent) {
    if (group === current) continue
    loadingContent.delete(group)
    disposeCachedContent(group)
  }
}

async function rebuild() {
  if (!scene) return
  const version = ++generation
  emit('progress',0,props.assets.length)
  const signature = contentSignature()
  const cached = contentCache.get(signature)
  const group = cached ?? new THREE.Group()
  let complete = true
  if (!cached) try {
    const models = new Map<string, ReturnType<typeof parsedCache.acquire>>()
    contentModels.set(group, models)
    loadingContent.add(group)
    let completed=0
    const previewPoses = loadPreviewPoses(props.assets)
    const tasks = props.assets.map(async (asset, index) => {
      const previewBindings=textureBindings(asset.bindings)
      const cacheKey = JSON.stringify([asset.assetId, previewBindings, nativePreview && asset.flipV])
      let source = models.get(cacheKey)
      if (!source) {
        source = parsedCache.acquire(cacheKey, async () => {
          const bytes = await getModelPreview(asset.assetId, previewBindings, asset.flipV)
          const { scene: model } = await new GLTFLoader().parseAsync(bytes, '')
          prepareMaterialTextures(model)
          return { model, bytes: Math.max(bytes.byteLength, previewBytes(model)) }
        })
        models.set(cacheKey, source)
      }
      const [parsed, poses] = await Promise.all([source.ready, previewPoses])
      if (disposed || version !== generation) return
      const pose = poses[index]
      const model = parsed.clone(true)
      const instance = new THREE.Group(); instance.position.z = asset.z; instance.rotation.y = asset.reversed ? Math.PI : 0
      const offset = new THREE.Group(); offset.position.z = asset.bogieOffset
      applyTransform(model, pose?.layer, asset.transform, asset.modelOffset)
      model.userData.isLayerRoot = true
      model.visible = asset.visible
      // Imported documents use the pack's reflected X axis. Undo that reflection
      // at the preview boundary so labels and asymmetric details match the source model.
      const coordinateFrame = new THREE.Group()
      coordinateFrame.scale.x = -1
      coordinateFrame.add(model)
      offset.add(coordinateFrame); instance.add(offset); group.add(instance)
      const flipped = new Map<THREE.BufferGeometry, THREE.BufferGeometry>()
      model.traverse(object => {
        object.userData.instanceKey = asset.key; object.userData.layerId = asset.layerId; object.userData.carriageId = asset.carriageId
        if (object.userData.partId) {
          const id = object.userData.partId
          applyTransform(object, pose?.parts[id], asset.partTransforms?.[id])
          object.userData.assetId = asset.assetId
        }
        if (asset.hiddenParts.includes(object.userData.partId)) object.visible = false
        if (object instanceof THREE.Mesh) {
          if (!nativePreview && asset.flipV !== Boolean(asset.legacyUvCorrection)) {
            const source = object.geometry
            const existing = flipped.get(source)
            const geometry = existing ?? source.clone()
            if (!existing) {
              const uv = geometry.getAttribute('uv')
              if (uv) { for (let index = 0; index < uv.count; index++) uv.setY(index, 1 - uv.getY(index)); uv.needsUpdate = true }
              flipped.set(source, geometry)
              ownedGeometries.add(geometry)
            }
            object.geometry = geometry
          }
          const stage = asset.partRenderStages?.[object.userData.partId] || asset.renderStage || 'EXTERIOR'
          const configure = (source: THREE.Material) => {
            const material = source.clone()
            ownedMaterials.add(material)
            if (material instanceof THREE.MeshStandardMaterial) {
              material.wireframe = props.wireframe
              if (translucentStage(stage)) { material.transparent = true; material.depthWrite = false }
              if (stage === 'ALWAYS_ON_LIGHT' || (props.vehicleLightsOn && (stage === 'LIGHT' || stage === 'INTERIOR' || stage === 'INTERIOR_TRANSLUCENT'))) {
                material.emissive = new THREE.Color(stage === 'LIGHT' || stage === 'ALWAYS_ON_LIGHT' ? 0xffffff : 0x777777)
                material.emissiveMap ||= material.map
                material.emissiveIntensity = stage === 'LIGHT' || stage === 'ALWAYS_ON_LIGHT' ? 1 : .4
              }
              rememberMaterialBase(material,stage)
            }
            return material
          }
          object.material = Array.isArray(object.material) ? object.material.map(configure) : configure(object.material)
        }
      })
    }).map(task=>task.finally(()=>{if(version===generation)emit('progress',++completed,props.assets.length)}))
    releaseSupersededContent(group)
    const results = await Promise.allSettled(tasks)
    const failure = results.find(result => result.status === 'rejected')
    if (failure?.status === 'rejected') throw failure.reason
  } catch (cause) { complete = false; if (version === generation) emit('error', cause instanceof Error ? cause.message : String(cause)) }
  if (cached) releaseSupersededContent(group)
  loadingContent.delete(group)
  if (disposed || version !== generation) { if (!cached) disposeCachedContent(group); return }
  if (!cached && complete) contentCache.set(signature,group)
  const previous = content
  restoreDoorPositions()
  if (previous) previewRoot.remove(previous)
  content = group; previewRoot.add(content)
  activeContentSignature = complete ? signature : ''
  const retainPrevious = !!previous && [...contentCache.values()].includes(previous)
  if (!retainPrevious) pipeline?.clearMaterials()
  environment?.replaceObjects(previous,content,previewRoot,retainPrevious)
  if(props.renderMode==='minecraft')scheduleMinecraftReflections()
  if (previous && previous !== content && !retainPrevious) disposeCachedContent(previous)
  if (cached) { contentCache.delete(signature); contentCache.set(signature,cached) }
  applyMaterialOverrides()
  if(renderer)filterModelTextures(content,renderer.capabilities.getMaxAnisotropy(),props.settings?.pixelTextures)
  if(renderer) renderer.shadowMap.needsUpdate=true
  applyDoorPreview(false)
  rebuildSpecialPartOverlay()
  updateSelection()
  for (const [key, stale] of contentCache) {
    if (contentCache.size <= 4 && !parsedCache.overBudget) break
    if (stale === content) continue
    contentCache.delete(key)
    environment?.releaseObjects(stale)
    pipeline?.clearMaterials()
    disposeCachedContent(stale)
  }
  if (!hasFramedContent) hasFramedContent = frameContent(false, true)
  observeThumbnail()
  emit('ready')
}
async function loadProjectRail(rail: RailDefinition) {
  const root = new THREE.Group()
  // Match the coordinate boundary used for train and rail editor assets.
  root.scale.x = -1
  try {
    const layers = rail.models.filter(layer => layer.visible)
    const poses = await loadPreviewPoses(layers)
    for (const [index, layer] of layers.entries()) {
      const asset = nativePreview ? undefined : await getModelAsset(layer.assetId)
      const { scene: model } = await new GLTFLoader().parseAsync(await getModelPreview(layer.assetId, layer.materialBindings, layer.flipTextureV), '')
      const pose = poses[index]
      root.add(model)
      prepareMaterialTextures(model)
      applyTransform(model, pose?.layer, layer.transform)
      const flipped = new Set<THREE.BufferGeometry>()
      model.traverse(object => {
        const id = object.userData.partId
        if (id) applyTransform(object, pose?.parts[id], layer.partTransforms?.[id])
        if (layer.hiddenParts?.includes(object.userData.partId)) object.visible = false
        if (object instanceof THREE.Mesh) {
          object.castShadow = true; object.receiveShadow = true
          if (!nativePreview && layer.flipTextureV !== Boolean(asset?.legacyUvCorrection) && !flipped.has(object.geometry)) {
            const uv = object.geometry.getAttribute('uv')
            if (uv) { for (let index=0;index<uv.count;index++) uv.setY(index,1-uv.getY(index)); uv.needsUpdate=true }
            flipped.add(object.geometry)
          }
        }
      })
    }
    return root
  } catch (cause) { disposeObject(root); throw cause }
}
async function rebuildRails() {
  if (!scene || disposed) return
  const version = ++railGeneration
  const rail = props.previewRail
  const key = JSON.stringify(rail ?? props.builtInRailId)
  let replacement: THREE.Group | undefined
  try {
    const positions = props.showRails ? railSegmentPositions(props.guides,rail?.repeatInterval ?? builtInRailInterval) : []
    const coverageKey = `${positions.length}:${positions[0] ?? ''}:${positions.at(-1) ?? ''}`
    if (railSourceKey === key && railCoverageKey === coverageKey && (props.showRails ? !!rails : !rails)) return
    if (props.showRails && (!railSource || railSourceKey !== key)) {
      replacement = rail ? await loadProjectRail(rail) : await loadPreviewRail(props.builtInRailId)
      if (disposed || version !== railGeneration) { disposeObject(replacement); return }
    }
    const nextSource = replacement ?? railSource
    const nextRails = props.showRails && nextSource && positions.length ? repeatRailModel(nextSource,props.guides,rail?.repeatInterval) : undefined
    pipeline?.clearMaterials()
    const previous = rails
    const oldSource = railSource
    if (previous) previewRoot.remove(previous)
    if (replacement) {
      railSource = replacement; railSourceKey = key; replacement = undefined
    }
    rails = nextRails
    if (rails) previewRoot.add(rails)
    environment?.replaceObjects(previous,rails,previewRoot)
    if (previous) disposeRepeatedRails(previous)
    if (oldSource && oldSource !== railSource) disposeObject(oldSource)
    railCoverageKey = coverageKey
    if(renderer){filterModelTextures(previewRoot,renderer.capabilities.getMaxAnisotropy(),props.settings?.pixelTextures);renderer.shadowMap.needsUpdate=true}
    requestRender()
  } catch (cause) {
    if (replacement) disposeObject(replacement)
    if (disposed || version !== railGeneration) return
    emit('error', `${t('railPreviewLoadFailed')} ${cause instanceof Error ? cause.message : String(cause)}`)
  }
}
function rebuildGuides() {
  if (!scene) return
  if (guides) { scene.remove(guides); disposeObject(guides) }
  guides = new THREE.Group()
  guides.visible = props.showCarriageFootprint
  for (const guide of props.guides) {
    const width=Math.max(.1,guide.width),length=Math.max(.1,guide.length)
    const plane=new THREE.Mesh(new THREE.PlaneGeometry(width,length),new THREE.MeshStandardMaterial({color:0x3f9fd4,emissive:0x3f9fd4,emissiveIntensity:.3,roughness:1,metalness:0,transparent:true,opacity:.14,side:THREE.DoubleSide,depthWrite:false}))
    plane.rotation.x=-Math.PI/2;plane.position.set(0,.012,guide.z);guides.add(plane)
    const shape=new THREE.BufferGeometry().setFromPoints([new THREE.Vector3(-width/2,.018,-length/2),new THREE.Vector3(width/2,.018,-length/2),new THREE.Vector3(width/2,.018,length/2),new THREE.Vector3(-width/2,.018,length/2)])
    const outline=new THREE.LineLoop(shape,new THREE.LineBasicMaterial({color:0x78c7ef}));outline.position.z=guide.z;guides.add(outline)
  }
  scene.add(guides)
  requestRender()
}

function rebuildSpecialPartOverlay() {
  specialPartOverlay.clear()
  if (!content || !props.showSpecialParts) {
    requestRender()
    return
  }
  const layers = new Map(props.assets.map(asset => [asset.key, asset]))
  const relative = new THREE.Matrix4()
  const rotation = new THREE.Matrix4()
  const translation = new THREE.Matrix4()
  content.updateWorldMatrix(true, true)
  content.traverseVisible(object => {
    if (!(object instanceof THREE.Mesh)) return
    const layer = layers.get(object.userData.instanceKey)
    if (!layer?.specialParts) return
    let part: THREE.Object3D | null = object
    while (part && !part.userData.partId && !part.userData.isLayerRoot) part = part.parent
    const behavior = layer.specialParts[part?.userData.partId]
    const kind = behavior?.kind
    if (!behavior || !kind || kind === 'NORMAL') return

    let root = part
    while (root && !root.userData.isLayerRoot) root = root.parent
    const modelFrame = root?.parent?.parent
    if (!modelFrame) return
    relative.copy(modelFrame.matrixWorld).invert().multiply(object.matrixWorld)
    let material = specialPartMaterials.get(kind)
    if (!material) {
      material = new THREE.MeshBasicMaterial({
        color: specialPartStyles[kind].color, opacity: 0.34, transparent: true,
        depthTest: false, depthWrite: false, toneMapped: false, side: THREE.DoubleSide,
      })
      specialPartMaterials.set(kind, material)
    }
    for (const instance of specialPartInstances(behavior, Boolean(layer.nativePartModel))) {
      const highlight = new THREE.Mesh(object.geometry, material)
      highlight.matrixAutoUpdate = false
      highlight.matrix.copy(modelFrame.matrixWorld)
        .multiply(translation.makeTranslation(...instance.offset))
        .multiply(rotation.makeRotationY(instance.flipped ? Math.PI : 0))
        .multiply(relative)
      highlight.renderOrder = 50
      highlight.userData.previewOverlay = true
      specialPartOverlay.add(highlight)
    }
  })
  requestRender()
}
function contentBounds(includeHidden = false) {
  content?.updateWorldMatrix(true, true)
  const bounds = new THREE.Box3(), meshBounds = new THREE.Box3()
  const expand = (object: THREE.Object3D) => {
    if (!(object instanceof THREE.Mesh)) return
    if (!object.geometry.boundingBox) object.geometry.computeBoundingBox()
    if (object.geometry.boundingBox) bounds.union(meshBounds.copy(object.geometry.boundingBox).applyMatrix4(object.matrixWorld))
  }
  if (includeHidden) content?.traverse(expand)
  else content?.traverseVisible(expand)
  return bounds
}
function positionCamera(target: THREE.PerspectiveCamera, box: THREE.Box3, mode: PreviewRenderMode) {
  const center=box.getCenter(new THREE.Vector3()); const size=Math.max(2,box.getSize(new THREE.Vector3()).length())
  target.position.copy(center).add(mode === 'minecraft' ? new THREE.Vector3(size*.72,size*.1-1,size*.82) : new THREE.Vector3(size*.65,size*.4-1,size*.75)); target.near=Math.max(.01,size/1000); target.far=Math.max(100,size*20); target.lookAt(center); target.updateProjectionMatrix(); return center
}
async function loadPreviewPoses(layers: readonly PreviewPoseInput[]): Promise<(PreviewPose | undefined)[]> {
  if (!nativePreview) return []
  const indices = new Map<string, number>()
  const inputs: PreviewPoseInput[] = []
  const inputIndex = layers.map(({ transform, modelOffset, partTransforms }) => {
    const edited = transform && (transform.translation.some(value => value !== 0)
      || transform.rotation.some(value => value !== 0) || transform.scale.some(value => value !== 1))
    if (!edited && !modelOffset?.some(value => value !== 0) && !Object.keys(partTransforms ?? {}).length) return -1
    const input = { transform, modelOffset, partTransforms }
    const key = JSON.stringify(input)
    const index = indices.get(key)
    if (index !== undefined) return index
    indices.set(key, inputs.length)
    return inputs.push(input) - 1
  })
  if (!inputs.length) return []
  const poses = await resolvePreviewPoses(inputs)
  return inputIndex.map(index => poses[index])
}

const rotationBasis = new THREE.Matrix3()
const rotationMatrix = new THREE.Matrix4()
function applyTransform(
  object: THREE.Object3D,
  pose?: ModelPose,
  browserTransform?: ModelTransform,
  browserOffset?: ModelTransform['translation'],
) {
  if (pose) {
    object.position.fromArray(pose.translation)
    rotationBasis.fromArray(pose.rotation.flat())
    object.quaternion.setFromRotationMatrix(rotationMatrix.setFromMatrix3(rotationBasis))
    object.scale.fromArray(pose.scale)
    return
  }
  if (nativePreview) return
  if (browserTransform) {
    object.position.fromArray(browserTransform.translation)
    object.rotation.set(...browserTransform.rotation, 'XYZ')
    object.scale.fromArray(browserTransform.scale)
  }
  if (browserOffset) {
    const [x, y, z] = browserOffset
    object.position.x -= x
    object.position.y += y
    object.position.z += z
  }
}

const doorPositions = new Map<THREE.Object3D, THREE.Vector3>()
function restoreDoorPositions() {
  for (const [object, position] of doorPositions) object.position.copy(position)
  doorPositions.clear()
}

function applyDoorPreview(refreshSelection = true) {
  const moved = doorPositions.size > 0
  restoreDoorPositions()
  const offsets = new Map<string, Map<string, DoorPreviewOffset>>()
  for (const offset of props.doorOffsets || []) {
    if (!offset.x && !offset.z) continue
    let parts = offsets.get(offset.layerId)
    if (!parts) offsets.set(offset.layerId, parts = new Map())
    for (const id of offset.partIds) parts.set(id, offset)
  }
  const inverseParent = new THREE.Matrix4()
  const axes = new THREE.Matrix3()
  const displacement = new THREE.Vector3()
  if (offsets.size) content?.traverse(object => {
    const offset = offsets.get(object.userData.layerId)?.get(object.userData.partId)
    if (!offset || offset.assetId !== object.userData.assetId || !object.parent) return
    let layerRoot: THREE.Object3D | null = object.parent
    while (layerRoot && !layerRoot.userData.isLayerRoot) layerRoot = layerRoot.parent
    if (!layerRoot?.parent) return
    // Exported motion is along the carriage axes after model transforms are baked.
    object.parent.updateWorldMatrix(true, false)
    inverseParent.copy(object.parent.matrixWorld).invert().multiply(layerRoot.parent.matrixWorld)
    axes.setFromMatrix4(inverseParent)
    doorPositions.set(object, object.position.clone())
    object.position.add(displacement.set(offset.x, 0, offset.z).applyMatrix3(axes))
  })
  if (refreshSelection && (moved || doorPositions.size)) {
    if (renderer) renderer.shadowMap.needsUpdate = true
    updateSelection()
  }
}
function updateProjection() {
  if (!camera || !host.value) return
  const aspect = Math.max(1, host.value.clientWidth) / Math.max(1, host.value.clientHeight)
  if (camera instanceof THREE.PerspectiveCamera) camera.aspect = aspect
  else { camera.left = -orthoHeight * aspect / 2; camera.right = orthoHeight * aspect / 2; camera.top = orthoHeight / 2; camera.bottom = -orthoHeight / 2 }
  camera.updateProjectionMatrix()
}
function frameContent(animate = true, allowHiddenFallback = false, includeGuides = false) {
  if (!camera || !controls) return false
  let box = contentBounds()
  // Establish a view for models saved with all parts hidden.
  if (box.isEmpty() && allowHiddenFallback) box = contentBounds(true)
  if (includeGuides) {
    for (const guide of props.guides) {
      box.expandByPoint(new THREE.Vector3(-guide.width / 2, 0, guide.z - guide.length / 2))
      box.expandByPoint(new THREE.Vector3(guide.width / 2, 0, guide.z + guide.length / 2))
    }
  }
  if (box.isEmpty()) return false
  const fromPosition = camera.position.clone(), fromTarget = controls.target.clone()
  const fromHeight = camera instanceof THREE.OrthographicCamera ? orthoHeight / camera.zoom : orthoHeight
  const center = box.getCenter(new THREE.Vector3()); const extent = box.getSize(new THREE.Vector3())
  const size = Math.max(2, extent.length()); camera.near = .01; camera.far = Math.max(1000, size * 20)
  if (camera instanceof THREE.PerspectiveCamera) {
    positionCamera(camera, box, props.renderMode)
    if (includeGuides) camera.position.lerp(center, .12)
  } else {
    const directions = {front: [0,0,1], back: [0,0,-1], left: [1,0,0], right: [-1,0,0], top: [0,1,0]} as const
    const view = props.cameraView === 'perspective' ? 'front' : props.cameraView ?? 'front'
    camera.up.set(0, view === 'top' ? 0 : 1, view === 'top' ? -1 : 0)
    camera.position.copy(center).add(new THREE.Vector3(...directions[view]).multiplyScalar(size * 2))
    const aspect = Math.max(1,host.value?.clientWidth ?? 1) / Math.max(1,host.value?.clientHeight ?? 1)
    const width = view === 'left' || view === 'right' ? extent.z : extent.x
    const height = view === 'top' ? extent.z : extent.y
    orthoHeight = Math.max(2, height, width / aspect) * 1.2; camera.zoom = 1; updateProjection()
  }
  if (props.renderMode === 'minecraft') minecraftFramed = true
  controls.target.copy(center); camera.lookAt(center); controls.update()
  const toPosition = camera.position.clone(), toTarget = controls.target.clone(), toHeight = orthoHeight
  cameraTween = undefined
  if (animate && !reducedMotion()) {
    orbitSettling = false
    camera.position.copy(fromPosition); controls.target.copy(fromTarget); orthoHeight = fromHeight; updateProjection(); camera.lookAt(fromTarget)
    cameraTween = {start: performance.now(), fromPosition, toPosition, fromTarget, toTarget, fromHeight, toHeight, duration: includeGuides ? 720 : 260}
  }
  requestRender()
  return true
}
function changeCamera() {
  if (!renderer) return
  cameraTween = undefined
  const oldTarget = controls?.target.clone() ?? new THREE.Vector3()
  if (camera instanceof THREE.PerspectiveCamera && controls) perspectivePose = {position: camera.position.clone(), target: oldTarget.clone(), zoom: camera.zoom}
  disposeControls()
  camera = props.cameraView && props.cameraView !== 'perspective' ? new THREE.OrthographicCamera(-10,10,10,-10,.01,10000) : new THREE.PerspectiveCamera(45,1,.01,10000)
  camera.position.set(8,4,12)
  pipeline?.setCamera(camera)
  controls = new OrbitControls(camera,renderer.domElement); controls.enableDamping = mouseControlMode.value === 'damping'
  controls.dampingFactor = orbitDamping
  controls.addEventListener('change', onOrbitChange)
  controls.enableRotate = camera instanceof THREE.PerspectiveCamera; controls.target.copy(oldTarget)
  if (camera instanceof THREE.PerspectiveCamera && perspectivePose) {
    camera.position.copy(perspectivePose.position); camera.zoom = perspectivePose.zoom
    controls.target.copy(perspectivePose.target); camera.lookAt(controls.target)
    updateProjection(); controls.update()
  } else { updateProjection(); frameContent(false) }
  requestRender()
}
function disposeControls() {
  orbitSettling = false
  previousOrbitFrameTime = undefined
  controls?.removeEventListener('change', onOrbitChange)
  controls?.dispose()
}
function captureThumbnail(carriageId: string, signature: string) {
  if (!renderer || !content) return
  const box = contentBounds(); if(box.isEmpty())return
  const center = box.getCenter(new THREE.Vector3()), extent = box.getSize(new THREE.Vector3())
  const thumbCamera = new THREE.PerspectiveCamera(30, 1.5, .01, 10000)
  const distance = Math.max(extent.y, extent.z / thumbCamera.aspect, .1) * .56 / Math.tan(Math.PI / 12)
  thumbCamera.position.copy(center).x += extent.x / 2 + distance
  thumbCamera.lookAt(center)
  const thumbScene=new THREE.Scene(),thumbContent=content.clone(true);thumbScene.add(thumbContent)
  const size = renderer.getSize(new THREE.Vector2()),ratio=renderer.getPixelRatio()
  let thumbPipeline:PreviewRenderer|undefined,thumbMap:PreviewEnvironmentMap|undefined,thumbEnvironment:PreviewEnvironment|undefined,data:string|undefined
  try {
    const settings=defaultViewportSettings('studio')
    thumbPipeline=new PreviewRenderer(renderer,thumbScene,thumbCamera)
    thumbMap=new PreviewEnvironmentMap(renderer)
    thumbEnvironment=new PreviewEnvironment(thumbScene,thumbMap.update('studio',settings),thumbPipeline.lighting)
    thumbEnvironment.apply(thumbContent,'studio',settings)
    thumbContent.traverse(object=>{if(object instanceof THREE.Mesh)for(const material of Array.isArray(object.material)?object.material:[object.material])material.wireframe=false})
    filterModelTextures(thumbContent,renderer.capabilities.getMaxAnisotropy(),false)
    thumbPipeline.setAO(settings.ambientOcclusion);thumbPipeline.setIndirect(settings.indirectIntensity)
    renderer.setPixelRatio(1);renderer.setSize(240,160,false);thumbPipeline.setSize(240,160,1);renderer.shadowMap.needsUpdate=true;thumbPipeline.render()
    data=renderer.domElement.toDataURL('image/png')
  } finally {
    renderer.setPixelRatio(ratio);renderer.setSize(size.x,size.y,false);renderer.shadowMap.needsUpdate=true
    if(content)filterModelTextures(content,renderer.capabilities.getMaxAnisotropy(),props.settings?.pixelTextures)
    thumbEnvironment?.dispose();thumbPipeline?.dispose();thumbMap?.dispose()
    requestRender()
  }
  if(data)emit('thumbnail', carriageId, signature, Uint8Array.from(atob(data.split(',')[1]!), character => character.charCodeAt(0)))
}
function observeThumbnail() {
  if (thumbnailTimer !== undefined) window.clearTimeout(thumbnailTimer)
  thumbnailTimer = undefined
  const carriageId = props.thumbnailCarriageId
  const signature = props.thumbnailModelSignature
  if (!carriageId || !signature || !needsThumbnail(signature, props.thumbnailSavedSignature)) return
  if (activeContentSignature !== contentSignature()) return

  thumbnailTimer = window.setTimeout(() => {
    thumbnailTimer = undefined
    if (disposed || carriageId !== props.thumbnailCarriageId || signature !== props.thumbnailModelSignature ||
      !needsThumbnail(signature, props.thumbnailSavedSignature) || activeContentSignature !== contentSignature()) return
    try { captureThumbnail(carriageId, signature) }
    catch (cause) { emit('error', cause instanceof Error ? cause.message : String(cause)) }
  }, 900)
}
function updateEnvironment() {
  lightingTween=undefined
  if(skyTimer!==undefined) {clearTimeout(skyTimer);skyTimer=undefined}
  pipeline?.clearMaterials()
  const settings = normalizeViewportSettings(props.renderMode, props.settings)
  activeSettings=settings
  if (environmentMap) environment?.setEnvironmentMap(environmentMap.update(props.renderMode, settings), environmentMap.background)
  environment?.apply(previewRoot, props.renderMode, settings, props.groundHeight)
  applyMaterialOverrides()
  if(props.renderMode==='minecraft')scheduleMinecraftReflections()
  pipeline?.setIndirect(props.wireframe ? 0 : settings.indirectIntensity*(props.renderMode==='minecraft'?minecraftAtmosphere(settings).illumination:1))
  if(renderer)filterModelTextures(previewRoot,renderer.capabilities.getMaxAnisotropy(),props.settings?.pixelTextures)
  pipeline?.setAO(props.settings?.ambientOcclusion !== false && !props.wireframe)
  if (renderer) { renderer.shadowMap.enabled = true; renderer.shadowMap.needsUpdate = true }
}
function scheduleMinecraftReflections() {
  if(skyTimer!==undefined)clearTimeout(skyTimer)
  skyTimer=window.setTimeout(()=>{
    skyTimer=undefined
    if(disposed || !scene || !environment || !environmentMap || props.renderMode!=='minecraft')return
    const latest=normalizeViewportSettings(props.renderMode,props.settings)
    environment.setEnvironmentMap(environmentMap.update('minecraft',latest),environmentMap.background)
    environment.refreshEnvironment()
    const hidden = [previewRoot, grid, guides].filter(object => object !== undefined)
    try {
      environment.setEnvironmentMap(environmentMap.captureMinecraftScene(scene,environment.reflectionCapturePosition(),hidden),environmentMap.background)
      environment.refreshEnvironment()
    } catch(cause) { emit('error',cause instanceof Error?cause.message:String(cause)) }
    requestRender()
  },120)
}
function updateViewportSettings() {
  lightingTween=undefined
  if(!renderer || !environment || !environmentMap) return
  const settings=normalizeViewportSettings(props.renderMode,props.settings)
  if(!environment.updateSettings(props.renderMode,settings)) {updateEnvironment();return}
  const previous=activeSettings
  activeSettings=settings
  if(previous?.pixelTextures!==settings.pixelTextures)filterModelTextures(previewRoot,renderer.capabilities.getMaxAnisotropy(),settings.pixelTextures)
  pipeline?.setAO(settings.ambientOcclusion && !props.wireframe)
  pipeline?.setIndirect(props.wireframe?0:settings.indirectIntensity*(props.renderMode==='minecraft'?minecraftAtmosphere(settings).illumination:1))
  if(!previous || previous.lightAzimuth!==settings.lightAzimuth || previous.lightElevation!==settings.lightElevation || previous.timeOfDay!==settings.timeOfDay || previous.sunAzimuthOffset!==settings.sunAzimuthOffset || previous.lightSize!==settings.lightSize || previous.shadowQuality!==settings.shadowQuality)renderer.shadowMap.needsUpdate=true
  if(props.renderMode==='minecraft')scheduleMinecraftReflections()
  else if(environmentMap.needsUpdate(props.renderMode,settings)) {
    if(skyTimer!==undefined)clearTimeout(skyTimer)
    skyTimer=window.setTimeout(()=>{
      skyTimer=undefined
      if(disposed || !environment || !environmentMap)return
      const latest=normalizeViewportSettings(props.renderMode,props.settings)
      environment.setEnvironmentMap(environmentMap.update(props.renderMode,latest),environmentMap.background)
      environment.refreshEnvironment()
      requestRender()
    },120)
  }
  requestRender()
}
const wireframeBase = new WeakMap<THREE.Material, {opacity: number; transparent: boolean; depthWrite: boolean}>()
const lastWireCamera = new THREE.Matrix4()
const lastWireProjection = new THREE.Matrix4()
let lastWireHeight = -1
let wireframeDirty = true
function applyWireframeMaterials() {
  wireframeDirty = true
  content?.traverse(object => {
    if (!(object instanceof THREE.Mesh)) return
    for (const material of Array.isArray(object.material) ? object.material : [object.material]) {
      if (!(material instanceof THREE.MeshStandardMaterial)) continue
      let base = wireframeBase.get(material)
      if (!base) {
        base = {opacity:material.opacity,transparent:material.transparent,depthWrite:material.depthWrite}
        wireframeBase.set(material,base)
      }
      const transparent = props.wireframe || base.transparent
      const depthWrite = props.wireframe ? false : base.depthWrite
      if (material.wireframe !== props.wireframe || material.transparent !== transparent || material.depthWrite !== depthWrite) material.needsUpdate = true
      material.wireframe = props.wireframe
      material.transparent = transparent
      material.depthWrite = depthWrite
      material.opacity = base.opacity
    }
  })
  requestRender()
}
const wireCenter = new THREE.Vector3()
function updateAdaptiveWireframe() {
  if (!props.wireframe || !camera || !renderer || !content) return
  const viewCamera = camera
  const height = renderer.domElement.clientHeight
  viewCamera.updateMatrixWorld()
  if (!wireframeDirty && height === lastWireHeight && lastWireCamera.equals(viewCamera.matrixWorld) && lastWireProjection.equals(viewCamera.projectionMatrix)) return
  lastWireCamera.copy(viewCamera.matrixWorld)
  lastWireProjection.copy(viewCamera.projectionMatrix)
  lastWireHeight = height
  wireframeDirty = false
  content.updateWorldMatrix(true,true)
  content.traverse(object => {
    if (!(object instanceof THREE.Mesh) || !isVisible(object)) return
    const geometry = object.geometry
    if (!geometry.boundingSphere) geometry.computeBoundingSphere()
    const sphere = geometry.boundingSphere
    if (!sphere) return
    wireCenter.copy(sphere.center).applyMatrix4(object.matrixWorld)
    const radius = sphere.radius * object.matrixWorld.getMaxScaleOnAxis()
    const projectedDiameter = viewCamera instanceof THREE.PerspectiveCamera
      ? radius * height / (Math.max(viewCamera.near, viewCamera.position.distanceTo(wireCenter)) * Math.tan(THREE.MathUtils.degToRad(viewCamera.fov / 2)))
      : 2 * radius * height * viewCamera.zoom / (viewCamera.top - viewCamera.bottom)
    const triangles = (geometry.index?.count ?? geometry.getAttribute('position')?.count ?? 0) / 3
    const opacity = wireframeOpacity(projectedDiameter,triangles)
    for (const material of Array.isArray(object.material) ? object.material : [object.material]) {
      const base = wireframeBase.get(material)
      if (base) material.opacity = base.opacity * opacity
    }
  })
}
function updateWireframe() { const settings=normalizeViewportSettings(props.renderMode,props.settings);pipeline?.setIndirect(props.wireframe?0:settings.indirectIntensity*(props.renderMode==='minecraft'?minecraftAtmosphere(settings).illumination:1));pipeline?.clearMaterials();pipeline?.setAO(props.settings?.ambientOcclusion !== false && !props.wireframe); if(renderer)renderer.shadowMap.needsUpdate=true;applyWireframeMaterials() }
function findSelectedObjects(): THREE.Object3D[] {
  const matches: THREE.Object3D[] = []
  if (!props.selectedLayer) return matches
  const partIds = new Set(props.selectedPartIds)
  let instanceKey = props.selectedInstanceKey
  content?.traverseVisible(object => {
    if (object.userData.layerId !== props.selectedLayer) return
    if (instanceKey && object.userData.instanceKey !== instanceKey) return
    const selected = partIds.size ? partIds.has(object.userData.partId) : object.userData.isLayerRoot
    if (!selected) return
    instanceKey ||= object.userData.instanceKey
    matches.push(object)
  })
  return matches
}

function updateSelection() {
  if (!scene) return
  const bounds = new THREE.Box3()
  const selectedObjects = findSelectedObjects()
  if (selectedObjects.length) {
    const meshBounds = new THREE.Box3()
    for (const selectedObject of selectedObjects) {
      selectedObject.updateWorldMatrix(true, true)
      selectedObject.traverseVisible(object => {
        if (!(object instanceof THREE.Mesh)) return
        if (!object.geometry.boundingBox) object.geometry.computeBoundingBox()
        if (object.geometry.boundingBox) bounds.union(meshBounds.copy(object.geometry.boundingBox).applyMatrix4(object.matrixWorld))
      })
    }
  }
  if (bounds.isEmpty()) {
    if (selection) {
      scene.remove(selection)
      disposeObject(selection)
      selection = undefined
    }
  } else if (selection) {
    selection.box.copy(bounds)
  } else {
    selection = new THREE.Box3Helper(bounds, 0xe0e3e9)
    scene.add(selection)
  }
  requestRender()
}
function isVisible(object: THREE.Object3D): boolean { return object.visible && (!object.parent || isVisible(object.parent)) }
function pointerDown(event:PointerEvent){pointerStart.set(event.clientX,event.clientY)}
function cancelTweenOnDrag(event: PointerEvent) {
  if (event.buttons && Math.hypot(event.clientX - pointerStart.x, event.clientY - pointerStart.y) > 4) cancelCameraTween()
}
function cancelCameraTween(){cameraTween=undefined}
function panToCarriage(z: number, length: number, width: number, closeUp: boolean) {
  if (!camera || !controls) return
  orbitSettling = false
  const fromPosition = camera.position.clone(), fromTarget = controls.target.clone()
  const offset = fromPosition.clone().sub(fromTarget)
  const toTarget = fromTarget.clone().setZ(z)
  let toHeight = orthoHeight
  if (closeUp) {
    const aspect = Math.max(.1, (host.value?.clientWidth || 1) / (host.value?.clientHeight || 1))
    const height = Math.max(width, length / aspect, 2) * 1.2
    toTarget.set(0, Math.max(1, width / 2), z)
    if (camera instanceof THREE.PerspectiveCamera) {
      offset.setLength(height / (2 * Math.tan(THREE.MathUtils.degToRad(camera.getEffectiveFOV() / 2))) + length / 6)
    } else toHeight = height * camera.zoom
  } else if (cameraTween?.carriagePan) {
    offset.copy(cameraTween.toPosition).sub(cameraTween.toTarget)
    toTarget.copy(cameraTween.toTarget).z = z
    toHeight = cameraTween.toHeight
  }
  const toPosition = toTarget.clone().add(offset)
  if (reducedMotion()) {
    cameraTween = undefined
    orthoHeight = toHeight
    updateProjection()
    camera.position.copy(toPosition)
    controls.target.copy(toTarget)
    camera.lookAt(toTarget)
  } else {
    cameraTween = { start: performance.now(), fromPosition, fromTarget, toPosition, toTarget,
      fromHeight: orthoHeight, toHeight, duration: closeUp ? 720 : 560, carriagePan: true }
  }
  requestRender()
}
function advanceCameraTween(now:number){
  if(!cameraTween||!camera||!controls)return
  const tween=cameraTween, progress=THREE.MathUtils.clamp((now-tween.start)/(tween.duration ?? 260),0,1)
  const blur = progress < 1 && autoCameraMotionBlur.value && !reducedMotion()
  const previousView = blur ? camera.matrixWorldInverse.clone() : undefined
  const previousProjection = blur ? camera.projectionMatrix.clone() : undefined
  const eased = progress ** 3 * (10 - 15 * progress + 6 * progress ** 2)
  camera.position.lerpVectors(tween.fromPosition,tween.toPosition,eased)
  controls.target.lerpVectors(tween.fromTarget,tween.toTarget,eased)
  if(camera instanceof THREE.OrthographicCamera){orthoHeight=THREE.MathUtils.lerp(tween.fromHeight,tween.toHeight,eased);updateProjection()}
  camera.lookAt(controls.target)
  if (previousView && previousProjection) {
    // Approximate the screen motion at the focus plane and normalize to a short exposure.
    const previousTarget = controls.target.clone().applyMatrix4(previousView)
    const perspective = camera instanceof THREE.PerspectiveCamera
    const previousDepth = perspective ? -previousTarget.z : 1
    const currentDepth = perspective ? camera.position.distanceTo(controls.target) : 1
    if (previousDepth > camera.near && currentDepth > camera.near) {
      previousTarget.applyMatrix4(previousProjection)
      const zoom = previousProjection.elements[5]! * currentDepth / (camera.projectionMatrix.elements[5]! * previousDepth) - 1
      const exposure = 22 / Math.max(8, now - (tween.lastFrame ?? tween.start))
      pipeline?.setCameraMotion(previousTarget.x * .5 * exposure, previousTarget.y * .5 * exposure, zoom * exposure)
    }
  }
  tween.lastFrame = now
  if(progress===1)cameraTween=undefined
}
function click(event: MouseEvent) {
  if (!renderer || !camera || !content || pointerStart.distanceTo(new THREE.Vector2(event.clientX,event.clientY))>4) return
  const bounds=renderer.domElement.getBoundingClientRect();const pointer=new THREE.Vector2((event.clientX-bounds.left)/bounds.width*2-1,-(event.clientY-bounds.top)/bounds.height*2+1)
  const raycaster=new THREE.Raycaster();raycaster.setFromCamera(pointer,camera)
  let current:THREE.Object3D|null|undefined=raycaster.intersectObject(content,true).find(hit=>isVisible(hit.object))?.object
  if(!current){emit('clearSelection');return}
  while(current&&!current.userData.partId)current=current.parent
  if(current?.userData.partId)emit('select',{partId:current.userData.partId,layerId:current.userData.layerId,carriageId:current.userData.carriageId,instanceKey:current.userData.instanceKey})
}
onMounted(()=>{
  if(!host.value)return
  scene=new THREE.Scene();scene.add(previewRoot,specialPartOverlay);scene.background=new THREE.Color(0x191b1f);camera=new THREE.PerspectiveCamera(45,1,.01,10000);camera.position.set(8,4,12)
  try { renderer=new THREE.WebGLRenderer({antialias:true}) } catch(cause) { emit('error',String(cause));emit('ready'); return }
  renderer.setPixelRatio(Math.min(devicePixelRatio,2));renderer.outputColorSpace=THREE.SRGBColorSpace;renderer.toneMapping=THREE.ACESFilmicToneMapping;renderer.toneMappingExposure=1;renderer.shadowMap.enabled=true;renderer.shadowMap.type=THREE.BasicShadowMap;renderer.shadowMap.autoUpdate=false;host.value.append(renderer.domElement)
  pipeline=new PreviewRenderer(renderer,scene,camera)
  changeCamera()
  environmentMap = new PreviewEnvironmentMap(renderer)
  environment = new PreviewEnvironment(scene, undefined, pipeline.lighting); updateEnvironment()
  grid=new THREE.GridHelper(100,100,0x42454b,0x26292e);grid.visible=props.showGrid;scene.add(grid)
  renderer.domElement.addEventListener('click',click);renderer.domElement.addEventListener('pointerdown',pointerDown);renderer.domElement.addEventListener('pointermove',cancelTweenOnDrag);renderer.domElement.addEventListener('wheel',cancelCameraTween)
  resize = new ResizeObserver(() => {
    if (!host.value || !renderer || !camera) return
    const { clientWidth, clientHeight } = host.value
    renderer.setSize(clientWidth, clientHeight, false)
    pipeline?.setSize(clientWidth, clientHeight, renderer.getPixelRatio())
    updateProjection()
    requestRender()
  })
  resize.observe(host.value)
  rebuildGuides()
  void rebuild()
  void rebuildRails()
})
watch(contentSignature,()=>void rebuild())
watch(scalarSignature,()=>{applyMaterialOverrides();observeThumbnail()})
watch(()=>[props.thumbnailCarriageId,props.thumbnailModelSignature,props.thumbnailSavedSignature],observeThumbnail)
watch(()=>JSON.stringify(props.guides),()=>{rebuildGuides();void rebuildRails()})
watch(() => props.showCarriageFootprint, visible => {
  if (guides) guides.visible = visible
  requestRender()
})
watch(() => [props.showSpecialParts, JSON.stringify(props.assets.map(asset => [asset.key, asset.specialParts, asset.nativePartModel]))], rebuildSpecialPartOverlay)
watch(()=>[props.showRails,JSON.stringify(props.previewRail),props.builtInRailId],()=>void rebuildRails())
watch(()=>props.groundHeight,updateEnvironment)
watch(()=>[props.selectedPartIds,props.selectedLayer,props.selectedInstanceKey],updateSelection)
watch(()=>props.doorOffsets,()=>applyDoorPreview())
watch(mouseControlMode, () => {
  // Recreate controls to discard any remaining inertia without moving the camera.
  if (!renderer || !camera || !controls) return
  const target = controls.target.clone()
  disposeControls()
  controls = new OrbitControls(camera, renderer.domElement)
  controls.target.copy(target)
  controls.enableDamping = mouseControlMode.value === 'damping'
  controls.dampingFactor = orbitDamping
  controls.enableRotate = camera instanceof THREE.PerspectiveCamera
  controls.addEventListener('change', onOrbitChange)
  requestRender()
})
watch(()=>props.cameraView,changeCamera)
watch(()=>props.showGrid, value => {
  if (grid) grid.visible = value
  requestRender()
})
watch(()=>props.wireframe,updateWireframe)
watch(()=>props.settings,updateViewportSettings,{deep:true})
watch(()=>props.renderMode,()=>{const from=environment?.lightingMood();updateEnvironment();const to=environment?.lightingMood();if(from&&to&&!reducedMotion()){lightingTween={start:performance.now(),from,to};environment?.blendLighting(from,to,0);modeTransitionKey.value++}updateWireframe();if(props.renderMode === 'minecraft' && !minecraftFramed)frameContent()})
onBeforeUnmount(()=>{disposed=true;generation++;railGeneration++;if(skyTimer!==undefined)clearTimeout(skyTimer);if(thumbnailTimer!==undefined)clearTimeout(thumbnailTimer);stopRendering();resize?.disconnect();disposeControls();pipeline?.dispose();environment?.dispose();environmentMap?.dispose();disposePreviewCache();if(rails){previewRoot.remove(rails);disposeRepeatedRails(rails)}if(railSource)disposeObject(railSource);specialPartOverlay.removeFromParent();specialPartOverlay.clear();specialPartMaterials.forEach(material=>material.dispose());if(scene)disposeObject(scene);renderer?.domElement.removeEventListener('pointermove',cancelTweenOnDrag);renderer?.domElement.removeEventListener('wheel',cancelCameraTween);renderer?.dispose();renderer?.domElement.remove()})
defineExpose({fitView:(includeGuides = false)=>frameContent(true, false, includeGuides), panToCarriage})
</script>
<template><div ref="host" class="model-viewport"><div v-if="modeTransitionKey" :key="modeTransitionKey" class="viewport-mode-wash" aria-hidden="true"/><svg class="orientation" viewBox="-45 -45 90 90" aria-hidden="true"><g v-for="axis in orientationAxes" :key="axis.name" :stroke="axis.color" :fill="axis.color"><line x1="0" y1="0" :x2="axis.x" :y2="axis.y" stroke-width="1.6"/><text :x="axis.x * 1.3" :y="axis.y * 1.3 + 4" text-anchor="middle" stroke="none">{{ axis.name }}</text></g></svg><div v-if="!assets.length" class="viewport-empty">{{ t('previewEmpty') }}</div></div></template>
<style scoped>.orientation{position:absolute;z-index:2;right:12px;top:12px;width:88px;height:88px;pointer-events:none;font-size:11px;font-weight:600}.model-viewport{position:relative;width:100%;height:100%;min-height:220px;overflow:hidden;background:#191b1f}.model-viewport :deep(canvas){display:block;width:100%;height:100%}.viewport-mode-wash{position:absolute;z-index:1;inset:0;pointer-events:none;background:#252930;animation:mode-reveal 260ms ease-out both}@keyframes mode-reveal{from{opacity:.22}to{opacity:0}}.viewport-empty{position:absolute;z-index:1;inset:0;display:grid;place-items:center;color:#77838e;font-size:12px;pointer-events:none}@media(prefers-reduced-motion:reduce){.viewport-mode-wash{animation:none;opacity:0}}</style>
