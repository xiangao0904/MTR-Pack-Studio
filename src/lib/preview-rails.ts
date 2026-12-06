import * as THREE from 'three'
import { OBJLoader } from 'three/examples/jsm/loaders/OBJLoader.js'
import { builtInRailInterval, builtInRails, type BuiltInRailId } from './rail-preview-options.ts'

export interface RailGuide { z: number; length: number }

// Keep draw counts low while allowing the camera and shadow frusta to cull
// sections of a long track independently.
const RAIL_INSTANCE_BATCH_SIZE = 64

/** Align repeated 0.6 m source segments on a fixed world grid, with a 2 m apron. */
export function railSegmentPositions(guides: RailGuide[], segmentLength: number): number[] {
  if (!Number.isFinite(segmentLength) || segmentLength <= 0) return []
  const valid = guides.filter(guide => Number.isFinite(guide.z) && Number.isFinite(guide.length) && guide.length > 0)
  if (!valid.length) return []
  const start = Math.floor((Math.min(...valid.map(guide => guide.z - guide.length / 2)) - 2) / segmentLength)
  const end = Math.ceil((Math.max(...valid.map(guide => guide.z + guide.length / 2)) + 2) / segmentLength)
  // Guard pathological documents without silently drawing a truncated track.
  if (end - start > 20000) throw new Error('Track preview exceeds the supported length.')
  return Array.from({ length: end - start + 1 }, (_, index) => (start + index) * segmentLength)
}

/** Repeat a built-in 0.6 m track segment or a project segment along Z. */
export function repeatRailModel(source: THREE.Group, guides: RailGuide[], repeatInterval?: number): THREE.Group {
  const positions = railSegmentPositions(guides, repeatInterval ?? builtInRailInterval)
  const group = new THREE.Group()
  group.name = 'Preview tracks'
  group.position.y = -0.75
  if (!positions.length) return group

  const origin = source.position.clone()
  if (repeatInterval === undefined) {
    const bounds = new THREE.Box3().setFromObject(source)
    if (bounds.isEmpty()) return group
    origin.set(-(bounds.min.x + bounds.max.x) / 2, -bounds.max.y, -(bounds.min.z + bounds.max.z) / 2)
  } else {
    origin.z = 0 // Project rails retain authored origin and layer offsets.
  }
  const template = source.clone(true)
  template.position.copy(origin)
  template.updateMatrixWorld(true)
  const meshes: THREE.Mesh[] = []
  let canBatch = template.matrixAutoUpdate
  template.traverseVisible(object => {
    if (object instanceof THREE.Group || object.constructor === THREE.Object3D) {
      canBatch &&= object.renderOrder === 0
      return
    }
    if (!(object instanceof THREE.Mesh) || object.type !== 'Mesh' || object.morphTargetInfluences?.length) {
      canBatch = false
      return
    }
    const materials = Array.isArray(object.material) ? object.material : [object.material]
    const determinant = object.matrixWorld.determinant()
    if (!Number.isFinite(determinant) || determinant === 0 || materials.some(material =>
      material.transparent || material instanceof THREE.MeshPhysicalMaterial && material.transmission > 0)) {
      canBatch = false
      return
    }
    meshes.push(object)
  })
  if (canBatch) {
    for (const mesh of meshes) addRailBatches(group, mesh, positions)
    return group
  }

  // Keep independent sorting for translucent rails and preserve special scene objects.
  for (const z of positions) {
    const segment = source.clone(true)
    segment.position.copy(origin)
    segment.position.z += z
    group.add(segment)
  }
  return group
}

function addRailBatches(group: THREE.Group, source: THREE.Mesh, positions: readonly number[]) {
  // Keep the authored basis, including any reflection, on the mesh. Three.js
  // uses the mesh determinant for face winding and expects positive instance matrices.
  const inverseBasis = new THREE.Matrix3().setFromMatrix4(source.matrixWorld).invert()
  const localTrackAxis = new THREE.Vector3(0, 0, 1).applyMatrix3(inverseBasis)
  const translation = new THREE.Matrix4()
  for (let first = 0; first < positions.length; first += RAIL_INSTANCE_BATCH_SIZE) {
    const count = Math.min(RAIL_INSTANCE_BATCH_SIZE, positions.length - first)
    const batch = new THREE.InstancedMesh(source.geometry, source.material, count)
    batch.name = source.name
    batch.layers.mask = source.layers.mask
    batch.renderOrder = source.renderOrder
    batch.castShadow = source.castShadow
    batch.receiveShadow = source.receiveShadow
    batch.frustumCulled = source.frustumCulled
    batch.customDepthMaterial = source.customDepthMaterial
    batch.customDistanceMaterial = source.customDistanceMaterial
    batch.matrixAutoUpdate = false
    batch.matrix.copy(source.matrixWorld)
    batch.matrix.elements[14] += positions[first]
    batch.matrixWorldNeedsUpdate = true
    for (let index = 0; index < count; index++) {
      const distance = positions[first + index] - positions[first]
      batch.setMatrixAt(index, translation.makeTranslation(
        localTrackAxis.x * distance, localTrackAxis.y * distance, localTrackAxis.z * distance,
      ))
    }
    batch.computeBoundingBox()
    group.add(batch)
  }
}

/** Repeats share source geometry and materials. Release only their own instance buffers. */
export function disposeRepeatedRails(root: THREE.Object3D) {
  root.traverse(object => {
    if (object instanceof THREE.InstancedMesh) object.dispose()
  })
}

export async function loadPreviewRail(id: BuiltInRailId = ''): Promise<THREE.Group> {
  const variant = builtInRails.find(rail => rail.id === id) ?? builtInRails[0]
  const model = await new OBJLoader().loadAsync(`/models/${variant.model}`)
  try {
    const texture = await new THREE.TextureLoader().loadAsync(`/models/${variant.texture}`)
    // Metasequoia stores top-left UVs, matching the normalized GLB pipeline.
    texture.flipY = false
    texture.colorSpace = THREE.SRGBColorSpace
    const material = new THREE.MeshStandardMaterial({ map: texture, roughness: .85, metalness: .1 })
    model.traverse(object => {
      if (!(object instanceof THREE.Mesh)) return
      for (const original of Array.isArray(object.material) ? object.material : [object.material]) original.dispose()
      object.material = material
      object.castShadow = true
      object.receiveShadow = true
    })
    return model
  } catch (error) {
    model.traverse(object => {
      if (!(object instanceof THREE.Mesh)) return
      object.geometry.dispose()
      for (const material of Array.isArray(object.material) ? object.material : [object.material]) material.dispose()
    })
    throw error
  }
}
