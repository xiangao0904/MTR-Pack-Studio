import test from 'node:test'
import assert from 'node:assert/strict'
import { toPreviewLayer } from '../src/lib/preview-layer.ts'

test('shared preview layers preserve model edits and keep instance placement separate', () => {
  const layer = {
    id: 'body',
    assetId: 'source',
    visible: false,
    flipTextureV: true,
    hiddenParts: ['panel'],
    materialBindings: [{ materialId: 'paint' }],
    transform: { translation: [1, 2, 3], rotation: [0, 0, 0], scale: [1, 1, 1] },
    partTransforms: { door: { translation: [0, 1, 0], rotation: [0, 0, 0], scale: [2, 1, 1] } },
    renderStage: 'EXTERIOR',
    partRenderStages: { door: 'INTERIOR' },
  }

  const left = toPreviewLayer(layer, {
    key: '1:body', carriageId: 'car', z: 20, reversed: true, bogieOffset: 7,
    hiddenByPlacement: ['door'],
  }, { legacyUvCorrection: true })
  const right = toPreviewLayer(layer, { key: '2:body', carriageId: 'car' })

  assert.deepEqual(left, {
    key: '1:body',
    assetId: 'source',
    layerId: 'body',
    carriageId: 'car',
    visible: false,
    z: 20,
    reversed: true,
    bogieOffset: 7,
    flipV: true,
    legacyUvCorrection: true,
    hiddenParts: ['panel', 'door'],
    bindings: layer.materialBindings,
    transform: layer.transform,
    partTransforms: layer.partTransforms,
    renderStage: 'EXTERIOR',
    partRenderStages: { door: 'INTERIOR' },
  })
  assert.deepEqual(right.hiddenParts, ['panel'])
  assert.deepEqual(layer.hiddenParts, ['panel'])
  assert.equal(right.z, 0)
  assert.equal(right.reversed, false)
  assert.equal(right.bogieOffset, 0)
})
