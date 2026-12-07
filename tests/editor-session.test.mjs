import test from 'node:test'
import assert from 'node:assert/strict'
import { createRenderer, ref } from 'vue'
import { useEditorSession } from '../src/lib/editor-session.ts'

test('a material drag makes one undo step and saves restored documents with the latest revision', async t => {
  const oldWindow = globalThis.window
  globalThis.window = new EventTarget()

  const document = ref()
  const writes = []
  let session
  const renderer = createRenderer({
    createComment: () => ({}),
    insert() {},
    remove() {},
  })
  const app = renderer.createApp({
    setup() {
      session = useEditorSession(document, {
        async save(snapshot) {
          writes.push(snapshot)
          return { ...snapshot, revision: snapshot.revision + 1 }
        },
        changed() {},
        status() {},
        error: assert.fail,
        blocked: () => false,
        async afterRestore() {},
      })
      return () => null
    },
  })
  app.mount({})
  t.after(() => {
    app.unmount()
    if (oldWindow === undefined) delete globalThis.window
    else globalThis.window = oldWindow
  })

  const layer = () => document.value.layer
  session.reset({ revision: 1, name: 'Model', layer: { id: 'layer', materialBindings: [] } })
  session.editMaterial(layer(), 'paint', { roughness: 0.3 }, false)
  session.editMaterial(layer(), 'paint', { roughness: 0.5 }, false)
  assert.equal(layer().materialBindings[0].properties.roughness, 0.5)
  assert.equal(writes.length, 0)
  session.editMaterial(layer(), 'paint', { roughness: 0.7 })
  await session.flush()
  assert.equal(writes[0].layer.materialBindings[0].properties.roughness, 0.7)

  await session.travelHistory('undo')
  assert.deepEqual(layer().materialBindings, [])
  assert.equal(session.canUndo.value, false)
  assert.equal(session.canRedo.value, true)

  await session.travelHistory('redo')
  assert.equal(layer().materialBindings[0].properties.roughness, 0.7)
  assert.deepEqual(writes.map(snapshot => snapshot.revision), [1, 2, 3])
  assert.equal(document.value.revision, 4)
})
