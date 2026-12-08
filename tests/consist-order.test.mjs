import test from 'node:test'
import assert from 'node:assert/strict'
import { moveConsistItem, nearestConsistSlot } from '../src/lib/consist-order.ts'

test('moving a slot takes the target position and keeps the other entries stable', () => {
  const items = ['a', 'b', 'c', 'd']
  assert.equal(moveConsistItem(items, 0, 2), true)
  assert.deepEqual(items, ['b', 'c', 'a', 'd'])
  assert.equal(moveConsistItem(items, 3, 1), true)
  assert.deepEqual(items, ['b', 'd', 'c', 'a'])
})

test('invalid and no-op moves leave the consist untouched', () => {
  const items = ['a', 'b', 'c']
  for (const [from, to] of [[0, 0], [-1, 1], [0, -1], [3, 0], [0, 3], [1.5, 2]]) {
    assert.equal(moveConsistItem(items, from, to), false, `${from} -> ${to}`)
    assert.deepEqual(items, ['a', 'b', 'c'])
  }
  assert.equal(moveConsistItem([], 0, 0), false)
})

test('drop targets follow the closest row and column, including a partially filled row', () => {
  const centers = [
    { x: 100, y: 50 }, { x: 200, y: 50 }, { x: 300, y: 50 },
    { x: 100, y: 150 }, { x: 200, y: 150 },
  ]
  assert.equal(nearestConsistSlot(centers, 90, 50), 0)
  assert.equal(nearestConsistSlot(centers, 160, 80), 1)
  assert.equal(nearestConsistSlot(centers, 260, 95), 2)
  assert.equal(nearestConsistSlot(centers, 90, 110), 3)
  assert.equal(nearestConsistSlot(centers, 400, 150), 4)
  assert.equal(nearestConsistSlot([], 100, 50), -1)
})
