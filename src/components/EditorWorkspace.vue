<script setup lang="ts">
import { ref } from 'vue'

defineProps<{
  layout?: 'vehicle' | 'static'
  showViewportTools?: boolean
}>()

const inspector = ref<HTMLElement>()
defineExpose({ inspector })
</script>

<template>
  <div :class="['editor-workspace', { 'editor-workspace--vehicle': layout === 'vehicle' }]">
    <slot name="toolbar" />
    <slot name="before-body" />
    <div class="editor-workspace__body">
      <aside class="editor-workspace__sidebar"><slot name="sidebar" /></aside>
      <main :class="['editor-workspace__center', { 'editor-workspace__center--with-tools': showViewportTools }]">
        <section class="editor-workspace__viewport"><slot name="viewport" /></section>
        <slot v-if="showViewportTools" name="viewport-tools" />
        <section class="editor-workspace__tree"><slot name="tree" /></section>
        <slot name="status" />
      </main>
      <aside ref="inspector" :class="['editor-workspace__inspector', { 'editor-workspace__inspector--with-scene': $slots['scene-settings'] }]">
        <slot name="scene-settings" />
        <slot name="inspector" />
      </aside>
    </div>
  </div>
</template>

<style scoped>
.editor-workspace {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}
.editor-workspace__body {
  flex: 1;
  display: grid;
  grid-template-columns: 210px minmax(260px, 1fr) 290px;
  min-height: 0;
}
.editor-workspace__sidebar,
.editor-workspace__inspector {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 14px;
  overflow: auto;
}
.editor-workspace__sidebar { border-right: 1px solid var(--e-border); }
.editor-workspace__inspector { border-left: 1px solid var(--e-border); }
.editor-workspace__center {
  display: grid;
  grid-template-rows: minmax(230px, 2fr) minmax(160px, 1fr);
  min-width: 0;
  min-height: 0;
}
.editor-workspace__viewport { position: relative; min-width: 0; min-height: 0; }
.editor-workspace__tree { overflow: auto; border-top: 1px solid var(--e-border); padding: 8px; }
:slotted(.editor-workspace__tree-filter) { width: 100%; margin-bottom: 8px; }

.editor-workspace--vehicle .editor-workspace__body {
  grid-template-columns: 220px minmax(280px, 1fr) 310px;
  padding-bottom: 25px;
}
.editor-workspace--vehicle .editor-workspace__sidebar {
  gap: 0;
  min-height: 0;
  padding: 0 8px 8px;
  overflow: visible;
  background: var(--e-surface);
}
.editor-workspace--vehicle .editor-workspace__center {
  grid-template-rows: minmax(200px, 1.86fr) minmax(155px, 1fr);
  background: var(--e-bg);
}
.editor-workspace--vehicle .editor-workspace__center--with-tools {
  grid-template-rows: minmax(190px, 1.86fr) 82px minmax(145px, 1fr);
}
.editor-workspace--vehicle .editor-workspace__viewport { border-bottom: 1px solid var(--e-border); }
.editor-workspace--vehicle .editor-workspace__tree {
  display: flex;
  flex-direction: column;
  min-height: 0;
  padding: 0;
  overflow: visible;
  border: 0;
  background: var(--e-surface);
}
.editor-workspace__inspector--with-scene {
  display: grid;
  grid-template-rows: minmax(120px, min(var(--scene-panel-height, 270px), calc(100% - 140px))) 8px minmax(132px, 1fr);
  gap: 0;
  min-height: 0;
  padding: 0;
  overflow: hidden;
  background: var(--e-surface);
}
@media (min-width: 1600px) {
  .editor-workspace--vehicle .editor-workspace__body { grid-template-columns: 220px minmax(280px, 1fr) 320px; }
}
@media (max-width: 1180px) {
  .editor-workspace--vehicle .editor-workspace__body { grid-template-columns: 210px minmax(260px, 1fr) 300px; }
}
@media (max-width: 1100px) {
  .editor-workspace__body { grid-template-columns: 175px minmax(220px, 1fr) 250px; }
}
@media (max-width: 950px) {
  .editor-workspace--vehicle .editor-workspace__body { grid-template-columns: 190px minmax(250px, 1fr) 280px; }
}
</style>
