import test from 'node:test'
import assert from 'node:assert/strict'
import { buildPartTree, flattenPartTree, partSelectionIds, setModelVisibility } from '../src/lib/model-tree.ts'
import { editPartBehaviors, specialPartInstances } from '../src/lib/mtr4-vehicle.ts'

const parts = [
  { id: 'a', name: 'Doors/Left' },
  { id: 'b', name: 'Doors/Right' },
  { id: 'c', name: 'Body' },
]

test('a visibility sweep applies one state across overlapping groups and mixed rows', () => {
  const body = { id: 'body', visible: true, hiddenParts: ['b', 'untouched'] }
  const bogie = { id: 'bogie', visible: false, hiddenParts: ['a', 'untouched'] }
  const targets = [
    { layerId: 'body', partIds: ['a', 'b'] },
    { layerId: 'body', partIds: ['b', 'c'] },
    { layerId: 'bogie', partIds: ['a'] },
  ]

  setModelVisibility([body, bogie], targets, false)
  assert.deepEqual(body.hiddenParts, ['b', 'untouched', 'a', 'c'])
  assert.deepEqual(bogie.hiddenParts, ['a', 'untouched'])
  assert.equal(bogie.visible, false)

  setModelVisibility([body, bogie], targets, true)
  assert.deepEqual(body.hiddenParts, ['untouched'])
  assert.deepEqual(bogie.hiddenParts, ['untouched'])
  assert.equal(bogie.visible, true)
})

test('hierarchy preserves stable part ids and descendant visibility targets', () => {
  const tree = buildPartTree(parts)
  assert.deepEqual(tree[0].partIds, ['a', 'b'])
  assert.deepEqual(flattenPartTree(tree, new Set(['group:/Doors'])).map(n => n.id), ['group:/Doors', 'c'])
  assert.deepEqual(flattenPartTree(tree, new Set()).map(n => n.depth), [0, 1, 1, 0])
})

test('search reveals matches inside collapsed groups without changing collapse state', () => {
  const collapsed = new Set(['group:/Doors'])
  assert.deepEqual(flattenPartTree(buildPartTree(parts), collapsed, 'right').map(n => n.id), ['group:/Doors', 'b'])
  assert.equal(collapsed.has('group:/Doors'), true)
})

test('flat names share groups only when a prefix repeats', () => {
  const tree = buildPartTree([{ id: 'a', name: 'Door_L' }, { id: 'b', name: 'Door_R' }, { id: 'c', name: 'Body_Shell' }])
  assert.deepEqual(tree.map(n => n.name), ['Door', 'Body_Shell'])
  assert.deepEqual(tree[0].partIds, ['a', 'b'])
})

test('OBJ rows follow source groups and target every mesh in the selected object', () => {
  const parts = [
    { id: 'body-a', name: 'body', objGroup: 'body-a' },
    { id: 'body-b', name: 'body', objGroup: 'body-a' },
    { id: 'body-c', name: 'body', objGroup: 'body-c' },
    { id: 'left', name: 'Door_L', objGroup: 'left' },
    { id: 'right', name: 'Door_R', objGroup: 'right' },
  ]
  const rows = flattenPartTree(buildPartTree(parts, 'obj'), new Set())
  assert.deepEqual(rows.map(row => row.name), ['body', 'body', 'Door_L', 'Door_R'])
  assert.deepEqual(rows.map(row => row.partIds), [['body-a', 'body-b'], ['body-c'], ['left'], ['right']])
  assert.deepEqual(partSelectionIds(parts, 'body-b'), ['body-a', 'body-b'])
  assert.deepEqual(partSelectionIds(parts, 'body-c'), ['body-c'])
})

test('assigning an OBJ object a role updates all material runs without changing other objects', () => {
  const parts = [
    { id: 'run-a', name: 'Threshold', objGroup: 'threshold' },
    { id: 'run-b', name: 'Threshold', objGroup: 'threshold' },
    { id: 'roof', name: 'Roof', objGroup: 'roof' },
  ]
  const ids = partSelectionIds(parts, buildPartTree(parts, 'obj')[0].id)
  assert.deepEqual(ids, ['run-a', 'run-b'])
  const saved = { 'run-a': { positions: [[1, 2, 3]] }, roof: { kind: 'WEATHER_COVER' } }
  const changed = editPartBehaviors(saved, ids, { kind: 'DOORWAY' })
  assert.deepEqual(changed, {
    'run-a': { positions: [[1, 2, 3]], kind: 'DOORWAY' },
    'run-b': { kind: 'DOORWAY' },
    roof: { kind: 'WEATHER_COVER' },
  })
  assert.deepEqual(editPartBehaviors(changed, ids), { roof: saved.roof })
})

test('MQO objects keep all material runs together and retain separate objects with the same name', () => {
  const parts = [
    { id: 'part-0-default', name: 'Door' }, { id: 'part-0-1', name: 'Door' },
    { id: 'part-2-0', name: 'Door' },
  ]
  const rows = buildPartTree(parts, 'mqo')
  assert.deepEqual(rows.map(row => row.partIds), [['part-0-default', 'part-0-1'], ['part-2-0']])
  assert.deepEqual(partSelectionIds(parts, rows[0].id, 'mqo'), rows[0].partIds)
  assert.deepEqual(partSelectionIds(parts, 'part-0-1', 'mqo'), rows[0].partIds)
})

test('special-part overlays use the implicit origin or the authored native and flipped positions', () => {
  assert.deepEqual(specialPartInstances({ kind: 'FLOOR' }, false), [{ offset: [0, 0, 0], flipped: false }])
  const part = { kind: 'DOORWAY', positions: [[16, 32, 48]], flippedPositions: [[64, 80, 96]] }
  assert.deepEqual(specialPartInstances(part, false), [
    { offset: [1, -2, -3], flipped: false }, { offset: [4, -5, 6], flipped: true },
  ])
  assert.deepEqual(specialPartInstances(part, true), [
    { offset: [-1, 2, -3], flipped: false }, { offset: [4, 5, -6], flipped: true },
  ])
  assert.deepEqual(specialPartInstances({ flippedPositions: [[16, 32, 48]] }, false), [
    { offset: [1, -2, 3], flipped: true },
  ])
})
