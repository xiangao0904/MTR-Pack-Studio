import test from 'node:test'
import assert from 'node:assert/strict'
import { needsThumbnail } from '../src/lib/thumbnail-refresh.ts'

test('a carriage with an imported model can capture its first thumbnail', () => {
  assert.equal(needsThumbnail(undefined, undefined), false)
  assert.equal(needsThumbnail('imported', undefined), true)
})

test('the first observation after an import or remount detects a stale thumbnail', () => {
  assert.equal(needsThumbnail('replacement', 'original'), true)
  assert.equal(needsThumbnail('replacement', 'replacement'), false)
})

test('selecting a carriage with a current thumbnail or reverting an edit needs no capture', () => {
  assert.equal(needsThumbnail('original', 'original'), false)
  assert.equal(needsThumbnail('other', 'other'), false)
  assert.equal(needsThumbnail('edited', 'original'), true)
  assert.equal(needsThumbnail('original', 'original'), false)
})
