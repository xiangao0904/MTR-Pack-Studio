import test from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import * as THREE from 'three'
import { OBJLoader } from 'three/examples/jsm/loaders/OBJLoader.js'
import { disposeRepeatedRails, loadPreviewRail, railSegmentPositions, repeatRailModel } from '../src/lib/preview-rails.ts'
import { builtInRailInterval, builtInRails } from '../src/lib/rail-preview-options.ts'
import { PreviewEnvironment } from '../src/lib/preview-environment.ts'

function instancePosition(mesh, index) {
  const matrix = new THREE.Matrix4()
  mesh.getMatrixAt(index, matrix)
  return new THREE.Vector3().setFromMatrixPosition(matrix).applyMatrix4(mesh.matrixWorld)
}

test('track coverage follows the complete consist in metres and rejects unbounded allocation', () => {
  const positions = railSegmentPositions([{ z: -30, length: 20 }, { z: 0, length: 20 }], .6)
  assert.ok(positions[0] <= -42)
  assert.ok(positions.at(-1) >= 12)
  for (let i=1;i<positions.length;i++) assert.ok(Math.abs(positions[i]-positions[i-1]-.6)<1e-10)
  assert.deepEqual(railSegmentPositions([], .6), [])
  assert.deepEqual(railSegmentPositions([{ z: NaN, length: 20 }], .6), [])
  assert.throws(() => railSegmentPositions([{ z: 0, length: 1e9 }], .6))
})

test('bundled complete rail model repeats along Z without duplicating or scaling the two rails', () => {
  const source = new OBJLoader().parse(fs.readFileSync(new URL('../public/models/rail.obj', import.meta.url), 'utf8'))
  const sourceBounds = new THREE.Box3().setFromObject(source)
  assert.ok(Math.abs(sourceBounds.max.z-sourceBounds.min.z-.6)<1e-6)
  assert.ok(Math.abs(sourceBounds.max.x-sourceBounds.min.x-2.337364)<1e-5)
  const tracks = repeatRailModel(source, [{ z: 10, length: 20 }])
  const bounds = new THREE.Box3().setFromObject(tracks)
  assert.ok(Math.abs(bounds.max.y + 0.75)<1e-7, 'track scenery is lowered by three quarters of a metre')
  assert.ok(bounds.min.z <= -2 && bounds.max.z >= 22)
  assert.equal(source.parent, null, 'source stays separately owned')
  assert.ok(tracks.children[0] instanceof THREE.InstancedMesh)
  assert.equal(tracks.children[0].geometry, source.children[0].geometry, 'segments share geometry')
  disposeRepeatedRails(tracks)
})

test('all bundled rail variants repeat on the same 0.6 metre pitch', () => {
  assert.equal(builtInRailInterval, .6)
  assert.equal(builtInRails.length, 3)
  for (const variant of builtInRails) {
    const source = new OBJLoader().parse(fs.readFileSync(new URL(`../public/models/${variant.model}`, import.meta.url), 'utf8'))
    assert.ok(fs.existsSync(new URL(`../public/models/${variant.texture}`, import.meta.url)))
    const tracks = repeatRailModel(source, [{ z: 0, length: 3 }])
    tracks.updateMatrixWorld(true)
    const batch = tracks.children[0]
    assert.ok(batch instanceof THREE.InstancedMesh && batch.count > 2, variant.id)
    assert.ok(Math.abs(instancePosition(batch, 1).z - instancePosition(batch, 0).z - .6) < 1e-6, variant.id)
    disposeRepeatedRails(tracks)
    source.traverse(object => { if (object instanceof THREE.Mesh) { object.geometry.dispose(); object.material.dispose() } })
  }
})


test('default rail texture preserves Metasequoia top-left UVs like imported GLB previews', async () => {
  const obj = fs.readFileSync(new URL('../public/models/rail.obj', import.meta.url), 'utf8')
  assert.ok(obj.startsWith('# Created by Metasequoia'))
  const source = new OBJLoader().parse(obj)
  const texture = new THREE.Texture()
  const objLoad = OBJLoader.prototype.loadAsync, textureLoad = THREE.TextureLoader.prototype.loadAsync
  OBJLoader.prototype.loadAsync = async () => source
  THREE.TextureLoader.prototype.loadAsync = async () => texture
  try {
    const loaded = await loadPreviewRail()
    assert.equal(loaded, source)
    assert.equal(texture.flipY, false)
    assert.equal(texture.colorSpace, THREE.SRGBColorSpace)
    loaded.traverse(object => {
      if (object instanceof THREE.Mesh) {
        assert.equal(object.material.map, texture)
        assert.equal(object.castShadow, true)
        assert.equal(object.receiveShadow, true)
      }
    })
  } finally {
    OBJLoader.prototype.loadAsync = objLoad
    THREE.TextureLoader.prototype.loadAsync = textureLoad
    source.traverse(object => { if (object instanceof THREE.Mesh) { object.geometry.dispose(); object.material.dispose() } })
    texture.dispose()
  }
})

test('each bundled rail selects its own model and texture', async () => {
  const requested = []
  const objLoad = OBJLoader.prototype.loadAsync, textureLoad = THREE.TextureLoader.prototype.loadAsync
  OBJLoader.prototype.loadAsync = async url => { requested.push(url); return new THREE.Group() }
  THREE.TextureLoader.prototype.loadAsync = async url => { requested.push(url); return new THREE.Texture() }
  try {
    for (const variant of builtInRails) await loadPreviewRail(variant.id)
    assert.deepEqual(requested, builtInRails.flatMap(variant => [`/models/${variant.model}`, `/models/${variant.texture}`]))
  } finally {
    OBJLoader.prototype.loadAsync = objLoad
    THREE.TextureLoader.prototype.loadAsync = textureLoad
  }
})


test('project tracks use their repeat interval and preserve their authored origin', () => {
  const source = new THREE.Group()
  source.position.set(.5, .2, 15)
  source.scale.x = -1
  source.rotation.y = .37
  const layer = new THREE.Group()
  layer.rotation.z = .19
  layer.scale.set(1.4, 1, .8)
  source.add(layer)
  const mesh = new THREE.Mesh(new THREE.BoxGeometry(2, .2, .6))
  mesh.position.set(.4, .3, .1)
  layer.add(mesh)
  const guides = [{ z: 0, length: 6 }]
  const positions = railSegmentPositions(guides, 1.25)
  const tracks = repeatRailModel(source, guides, 1.25)
  tracks.updateMatrixWorld(true)
  assert.equal(tracks.position.y, -0.75, 'project tracks receive the same scene offset')
  const batch = tracks.children[0]
  assert.ok(batch instanceof THREE.InstancedMesh)
  assert.equal(batch.count, positions.length)
  assert.ok(batch.matrixWorld.determinant() < 0, 'reflection stays on the rendered mesh')
  const manual = source.clone(true)
  manual.position.y += tracks.position.y
  const local = new THREE.Matrix4()
  const vertex = new THREE.Vector3(.6, .2, -.2)
  for (const index of [0, positions.length - 1]) {
    manual.position.z = positions[index]
    manual.updateMatrixWorld(true)
    batch.getMatrixAt(index, local)
    assert.equal(local.determinant(), 1, 'instance has a positive determinant')
    const expected = vertex.clone().applyMatrix4(manual.children[0].children[0].matrixWorld)
    const actual = vertex.clone().applyMatrix4(local).applyMatrix4(batch.matrixWorld)
    assert.ok(expected.distanceTo(actual) < 1e-6)
  }
  assert.equal(source.position.z, 15)
  disposeRepeatedRails(tracks)
  mesh.geometry.dispose(); mesh.material.dispose()
})

test('long rails batch visible sections, fit shadow bounds, and release only instance buffers', () => {
  const source = new THREE.Group()
  const mesh = new THREE.Mesh(new THREE.BoxGeometry(2, .2, .6))
  mesh.castShadow = true
  const hidden = new THREE.Group()
  hidden.visible = false
  hidden.add(mesh.clone())
  source.add(mesh, hidden)
  const guides = [{ z: 100, length: 160 }]
  const positions = railSegmentPositions(guides, .6)
  const tracks = repeatRailModel(source, guides, .6)
  const batches = tracks.children
  assert.equal(positions.length, 275)
  assert.equal(batches.length, 5)
  assert.equal(batches.reduce((count, batch) => count + batch.count, 0), positions.length)
  assert.ok(batches.every(batch => batch.castShadow && batch.frustumCulled && batch.geometry === mesh.geometry))

  const scene = new THREE.Scene()
  const root = new THREE.Group()
  scene.add(root)
  const environment = new PreviewEnvironment(scene)
  environment.apply(root, 'studio')
  root.add(tracks)
  environment.replaceObjects(undefined, tracks, root)
  const light = scene.getObjectByProperty('type', 'DirectionalLight')
  assert.ok(Math.abs(light.target.position.z - (positions[0] + positions.at(-1)) / 2) < 1e-6)
  const camera = light.shadow.camera
  camera.updateMatrixWorld(true)
  for (const z of [positions[0], positions.at(-1)]) {
    const projected = new THREE.Vector3(0, -.75, z).project(camera)
    assert.ok(Math.abs(projected.x) <= 1 && Math.abs(projected.y) <= 1 && Math.abs(projected.z) <= 1)
  }

  let batchDisposals = 0
  let sourceDisposals = 0
  for (const batch of batches) batch.addEventListener('dispose', () => batchDisposals++)
  mesh.geometry.addEventListener('dispose', () => sourceDisposals++)
  mesh.material.addEventListener('dispose', () => sourceDisposals++)
  root.remove(tracks)
  environment.replaceObjects(tracks, undefined, root)
  disposeRepeatedRails(tracks)
  assert.equal(batchDisposals, batches.length)
  assert.equal(sourceDisposals, 0)
  environment.dispose()
  mesh.geometry.dispose()
  mesh.material.dispose()
})

test('transparent rails keep separately sortable meshes', () => {
  const source = new THREE.Group()
  const mesh = new THREE.Mesh(new THREE.BoxGeometry(2, .2, .6), new THREE.MeshStandardMaterial({ transparent: true, opacity: .5 }))
  source.add(mesh)
  const guides = [{ z: 1, length: 3 }]
  const tracks = repeatRailModel(source, guides, .6)
  const positions = railSegmentPositions(guides, .6)
  assert.deepEqual(tracks.children.map(child => child.position.z), positions)
  assert.ok(tracks.children.every(child => child.children[0] instanceof THREE.Mesh && !(child.children[0] instanceof THREE.InstancedMesh)))
  mesh.geometry.dispose()
  mesh.material.dispose()
})
