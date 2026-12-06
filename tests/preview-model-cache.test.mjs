import assert from 'node:assert/strict'
import test from 'node:test'
import { PreviewModelCache } from '../src/lib/preview-model-cache.ts'

const preview = (model, bytes = 5) => async () => ({ model, bytes })

test('parsed sources stay alive until their last scene releases them', async () => {
  const disposed = []
  const cache = new PreviewModelCache(1, 10, model => disposed.push(model))
  const first = cache.acquire('a', preview('a'))
  const clone = cache.acquire('a', preview('duplicate'))
  assert.equal(await first.ready, 'a')
  assert.equal(await clone.ready, 'a')
  const second = cache.acquire('b', preview('b'))
  assert.equal(await second.ready, 'b')
  assert.equal(cache.overBudget, true)
  first.release()
  first.release()
  assert.deepEqual(disposed, [])
  clone.release()
  assert.deepEqual(disposed, ['a'])
  assert.equal(cache.overBudget, false)
  second.release()
  cache.close()
  assert.deepEqual(disposed, ['a', 'b'])
})

test('byte pressure evicts the least recently used unpinned source', async () => {
  const disposed = []
  const cache = new PreviewModelCache(10, 10, model => disposed.push(model))
  const first = cache.acquire('a', preview('a'))
  await first.ready
  first.release()
  const second = cache.acquire('b', preview('b'))
  await second.ready
  second.release()
  const reused = cache.acquire('a', preview('unexpected'))
  assert.equal(await reused.ready, 'a')
  reused.release()
  const third = cache.acquire('c', preview('c'))
  await third.ready
  assert.deepEqual(disposed, ['b'])
  third.release()
  cache.close()
})

test('unmount disposes an unleased source that resolves late', async () => {
  const disposed = []
  const cache = new PreviewModelCache(1, 10, model => disposed.push(model))
  let resolve
  const pending = new Promise(done => { resolve = done })
  const lease = cache.acquire('pending', () => pending)
  cache.close()
  lease.release()
  resolve({ model: 'late', bytes: 5 })
  await lease.ready
  assert.deepEqual(disposed, ['late'])
})

test('a failed parse can be retried without releasing its replacement', async () => {
  const disposed = []
  const cache = new PreviewModelCache(1, 10, model => disposed.push(model))
  const failed = cache.acquire('a', async () => { throw new Error('parse') })
  await assert.rejects(failed.ready, /parse/)
  const retried = cache.acquire('a', preview('success'))
  failed.release()
  assert.equal(await retried.ready, 'success')
  cache.close()
  assert.deepEqual(disposed, [])
  retried.release()
  assert.deepEqual(disposed, ['success'])
})
