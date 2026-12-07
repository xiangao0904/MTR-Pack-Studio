import assert from 'node:assert/strict'
import test from 'node:test'
import { prepareModelImport } from '../src/lib/model-import.ts'
import { setMaterialProperties, setMaterialTexture } from '../src/lib/model-material.ts'

test('model import resolves newly exposed dependencies and uses their basenames', async () => {
  const picked = []
  const result = await prepareModelImport({
    chooseModelFile: async () => 'C:/models/vehicle.obj',
    analyzeModelImport: async (path, overrides) => {
      assert.equal(path, 'C:/models/vehicle.obj')
      if (!overrides['vehicle.mtl']) return { missingDependencies: ['C:\\models\\vehicle.mtl'] }
      if (!overrides['paint.png']) return { missingDependencies: ['C:/textures/paint.png'] }
      return { missingDependencies: [] }
    },
    chooseModelDependency: async name => {
      picked.push(name)
      return `D:/library/${name}`
    },
    unresolvedDependency: name => `Missing: ${name}`,
  })

  assert.deepEqual(picked, ['vehicle.mtl', 'paint.png'])
  assert.deepEqual({ ...result.overrides }, {
    'vehicle.mtl': 'D:/library/vehicle.mtl',
    'paint.png': 'D:/library/paint.png',
  })
})

test('cancelling a missing dependency returns no import source', async () => {
  const result = await prepareModelImport({
    chooseModelFile: async () => 'vehicle.obj',
    analyzeModelImport: async () => ({ missingDependencies: ['textures/paint.png'] }),
    chooseModelDependency: async () => null,
    unresolvedDependency: name => `Missing: ${name}`,
  })
  assert.equal(result, null)
})

test('a dependency that stays missing after replacement reports an error', async () => {
  await assert.rejects(prepareModelImport({
    chooseModelFile: async () => 'vehicle.obj',
    analyzeModelImport: async () => ({ missingDependencies: ['textures/paint.png'] }),
    chooseModelDependency: async () => 'D:/library/paint.png',
    unresolvedDependency: name => `Missing: ${name}`,
  }), { message: 'Missing: paint.png' })
})

test('standard PBR maps bind at full strength while other channels retain existing settings', () => {
  const layer = { materialBindings: [] }
  setMaterialProperties(layer, 'body', { opacity: 0.4, roughness: 0.3, metalness: 0 })
  setMaterialTexture(layer, 'body', 'base-color')
  setMaterialTexture(layer, 'body', 'normal-image', 'normal')
  assert.equal(layer.materialBindings[0].properties.roughness, 0.3)
  setMaterialTexture(layer, 'body', 'metal-image', 'metalness')
  setMaterialTexture(layer, 'body', 'rough-image', 'roughness')
  setMaterialTexture(layer, 'body', 'emission-image', 'emissive')

  assert.deepEqual(layer.materialBindings, [{
    materialId: 'body',
    textureAssetId: 'base-color',
    properties: {
      opacity: 0.4,
      roughness: 1,
      metalness: 1,
      emissive: [1, 1, 1],
      maps: { normal: 'normal-image', metalness: 'metal-image', roughness: 'rough-image', emissive: 'emission-image' },
    },
  }])
})
