import test from 'node:test'
import assert from 'node:assert/strict'
import { buildPartTree, flattenPartTree, partSelectionIds, setModelVisibility } from '../src/lib/model-tree.ts'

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
