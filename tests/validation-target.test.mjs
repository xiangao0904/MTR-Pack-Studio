import test from 'node:test'
import assert from 'node:assert/strict'
import { sameContent, validationContent } from '../src/lib/validation-target.ts'

const issue = { severity: 'error', message: 'Invalid model' }

test('export validation accepts a generic content target and supports legacy issue IDs', () => {
  const content = { kind: 'new_resource', id: 'entry' }
  assert.deepEqual(validationContent({ ...issue, content, trainId: 'legacy' }), content)
  assert.deepEqual(validationContent({ ...issue, eyeCandyId: 'candy' }), { kind: 'eye_candy', id: 'candy' })
  assert.deepEqual(validationContent({ ...issue, railId: 'rail' }), { kind: 'rail', id: 'rail' })
  assert.deepEqual(validationContent({ ...issue, trainId: 'train', carriageId: 'carriage' }), { kind: 'train', id: 'train' })
  assert.equal(validationContent(issue), undefined)
})

test('validation navigation matches both content kind and ID', () => {
  const target = { kind: 'rail', id: 'same-id' }
  assert.equal(sameContent({ kind: 'train', id: 'same-id' }, target), false)
  assert.equal(sameContent({ kind: 'rail', id: 'other-id' }, target), false)
  assert.equal(sameContent(undefined, target), false)
  assert.equal(sameContent({ ...target, name: 'Rail' }, target), true)
})
