<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { ArrowRight, Clock3, Folder, FolderOpen, Grid2X2, HelpCircle, Home, Info, List, Minus, MoreHorizontal, Plus, Save, Search, Settings2, Square, X } from '@lucide/vue'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { listen } from '@tauri-apps/api/event'
import { locale, t, type MessageKey } from './i18n'
import ProjectWorkspace from './components/ProjectWorkspace.vue'
import ProjectArtwork from './components/ProjectArtwork.vue'
import LoadingProgress from './components/LoadingProgress.vue'
import SettingsPage from './components/SettingsPage.vue'
import { chooseProjectSavePath, closeProject, createProject, loadRecentProjects, openProject, removeRecentProject, revealProjectInFileManager, saveProject, takePendingProjectPath, type ProjectSummary } from './lib/projects'

function displayPath(path: string): string {
  if (path.startsWith('\\\\?\\UNC\\')) return `\\\\${path.slice(8)}`
  if (/^\\\\\?\\[a-zA-Z]:\\/.test(path)) return path.slice(4)
  return path
}

type Page = 'home' | 'recent' | 'all'
const page = ref<Page>('home')
const settingsOpen = ref(false)
const settingsButton = ref<HTMLButtonElement>()
const view = ref<'list' | 'grid'>('list')
const projects = ref<ProjectSummary[]>([])
const query = ref('')
const creating = ref(false)
const projectName = ref('')
const projectFile = ref('')
const busy = ref(true)
const saving = ref(false)
const busyLabel = ref<MessageKey>('loadingProject')
const notice = ref('')
const projectMenu = shallowRef<{ path: string; trigger: HTMLButtonElement }>()
const projectMenuElement = ref<HTMLElement>()
const activeProject = ref<ProjectSummary | null>(null)
const screenSwitching = ref(false)
function beginScreenSwitch() {
  if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) return
  screenSwitching.value = true
}
function endScreenSwitch() { screenSwitching.value = false }
const workspace = ref<{ flush: () => Promise<void>; overview: () => Promise<void> }>()
const editorContext = ref<{name:string;status:'saving'|'saved'|'failed'}>({name:'',status:'saved'})
const editing = computed(()=>!!activeProject.value && !!editorContext.value.name)
const filteredProjects = computed(() => projects.value.filter(project => `${project.name} ${project.path}`.toLowerCase().includes(query.value.toLowerCase())))

const desktopListeners: (() => void)[] = []
let unmounted = false
let closing = false
function keepListener(unlisten: () => void) { if (unmounted) unlisten(); else desktopListeners.push(unlisten) }
onBeforeUnmount(() => { unmounted = true; desktopListeners.forEach(unlisten => unlisten()) })
onMounted(async () => {
  window.addEventListener('pointerdown', dismissProjectMenu, true)
  window.addEventListener('resize', dismissProjectMenu)
  keepListener(() => {
    window.removeEventListener('pointerdown', dismissProjectMenu, true)
    window.removeEventListener('resize', dismissProjectMenu)
  })
  try { await refreshProjects() } finally { busy.value=false }
  if (isDesktop) {
    keepListener(await listen('open-project-file', async () => {
      const path = await takePendingProjectPath()
      if (path) await openExternalProject(path)
    }))
    keepListener(await getCurrentWindow().onCloseRequested(async event => {
      if (closing) { event.preventDefault(); return }
      closing = true
      try {
        if (activeProject.value) await flushWorkspace()
      } catch (error) { closing = false; event.preventDefault(); showError(error) }
    }))
    const pending = await takePendingProjectPath()
    if (pending) await openExternalProject(pending)
  }
})
async function refreshProjects() { try { projects.value = await loadRecentProjects() } catch (error) { showError(error) } }
async function flushWorkspace() { if (workspace.value) await workspace.value.flush(); else await saveProject() }
async function saveNow() {
  if (saving.value) return
  saving.value = true
  try {
    await flushWorkspace()
    notice.value = t('projectSaved')
  } catch (error) {
    showError(error)
  } finally {
    saving.value = false
  }
}
function showError(error: unknown) { notice.value = error instanceof Error ? error.message : String(error) }
const isDesktop = '__TAURI_INTERNALS__' in window
async function windowAction(action: 'minimize' | 'toggleMaximize' | 'close') {
  if (!isDesktop) return
  try { await getCurrentWindow()[action]() } catch (error) { showError(error) }
}
async function dragTitlebar(event: MouseEvent) {
  if (!isDesktop || event.button !== 0 || (event.target as Element).closest('button')) return
  try {
    if (event.detail === 2) await getCurrentWindow().toggleMaximize()
    else await getCurrentWindow().startDragging()
  } catch (error) { showError(error) }
}
async function chooseProject() {
  try { busyLabel.value='loadingProject';busy.value = true; if (activeProject.value) await flushWorkspace(); const project = await openProject(); if (project) { activeProject.value = project; await refreshProjects() } }
  catch (error) { showError(error) } finally { busy.value = false }
}
async function chooseProjectFile() {
  try { const path = await chooseProjectSavePath(projectName.value.trim() || t('untitledProject')); if (path) projectFile.value = path }
  catch (error) { showError(error) }
}
async function submitProject() {
  if (!projectName.value.trim()) return
  try {
    busyLabel.value='saving';busy.value = true
    if (activeProject.value) await flushWorkspace()
    if (!projectFile.value.trim()) {
      const path = await chooseProjectSavePath(projectName.value.trim())
      if (!path) return
      projectFile.value = path
    }
    activeProject.value = await createProject(projectName.value.trim(), projectFile.value.trim())
    creating.value = false; projectName.value = ''; projectFile.value = ''
    await refreshProjects()
  } catch (error) { showError(error) } finally { busy.value = false }
}
async function reopenProject(project: ProjectSummary) {
  busyLabel.value='loadingProject';busy.value=true
  try { if (activeProject.value) await flushWorkspace(); activeProject.value = await openProject(project.path); await refreshProjects() } catch (error) { showError(error) }
  finally {busy.value=false}
}
async function forgetProject(path: string) {
  closeProjectMenu()
  try { await removeRecentProject(path); await refreshProjects() } catch (error) { showError(error) }
}
async function revealProject(path: string) {
  closeProjectMenu(true)
  try { await revealProjectInFileManager(path) } catch { notice.value = t('revealProjectFailed') }
}
function closeProjectMenu(restoreFocus = false) {
  const trigger = projectMenu.value?.trigger
  projectMenu.value = undefined
  if (restoreFocus) trigger?.focus({ preventScroll: true })
}
function dismissProjectMenu(event: Event) {
  const menu = projectMenu.value
  if (!menu) return
  const target = event.target
  if (target instanceof Node && (menu.trigger.contains(target) || projectMenuElement.value?.contains(target))) return
  closeProjectMenu()
}
async function showProjectMenu(path: string, event: MouseEvent) {
  const context = event.type === 'contextmenu'
  const element = event.currentTarget as HTMLElement
  const trigger = context ? element.querySelector<HTMLButtonElement>('.row-menu button') : element as HTMLButtonElement
  if (!trigger) return
  if (!context && projectMenu.value?.path === path) {
    closeProjectMenu(true)
    return
  }

  const menu = { path, trigger }
  projectMenu.value = menu
  const rect = trigger.getBoundingClientRect()
  const atPointer = context && event.button === 2
  const anchorX = atPointer ? event.clientX : rect.right
  const anchorY = atPointer ? event.clientY : rect.bottom + 4
  await nextTick()
  const popup = projectMenuElement.value
  if (!popup || projectMenu.value !== menu) return
  const margin = 8
  const width = popup.offsetWidth
  const height = popup.offsetHeight
  const left = atPointer ? anchorX : anchorX - width
  const top = anchorY + height <= window.innerHeight - margin ? anchorY : (atPointer ? anchorY : rect.top - 4) - height
  popup.style.left = `${Math.max(margin, Math.min(left, window.innerWidth - width - margin))}px`
  popup.style.top = `${Math.max(margin, top)}px`
  popup.querySelector('button')?.focus({ preventScroll: true })
}
watch([activeProject, settingsOpen], () => closeProjectMenu())
async function returnHome() {
  busyLabel.value='saving';busy.value=true
  try { await flushWorkspace(); await closeProject(); activeProject.value = null; await refreshProjects() } catch (error) { showError(error) }
  finally {busy.value=false}
}
async function openExternalProject(path: string) {
  busyLabel.value='loadingProject';busy.value=true
  try {
    if (activeProject.value?.path === path) return
    if (activeProject.value) await flushWorkspace()
    const project = await openProject(path)
    if (project) activeProject.value = project
    await refreshProjects()
  } catch (error) { showError(error) }
  finally {busy.value=false}
}
async function toggleSettings() {
  notice.value = ''
  settingsOpen.value = !settingsOpen.value
  if (!settingsOpen.value) {
    await nextTick()
    settingsButton.value?.focus()
  }
}
function handleSettingsKey(event: KeyboardEvent) {
  if (settingsOpen.value) event.stopPropagation()
}
function dateLabel(timestamp: number) {
  const date = new Date(timestamp)
  return date.toDateString() === new Date().toDateString() ? t('today') : date.toLocaleDateString(locale.value === 'en' ? 'en-US' : locale.value, { month: 'short', day: 'numeric', year: 'numeric' })
}
</script>

<template>
  <div :class="['app-shell', {'studio-shell': activeProject, 'settings-open': settingsOpen}]" @keydown="handleSettingsKey">
    <header :class="['titlebar',{'workspace-titlebar':activeProject}]" @mousedown="dragTitlebar">
      <div class="brand-mark">M</div><div class="brand-copy"><div class="brand-name">MTR Pack Studio <span class="beta">{{ t('beta') }}</span></div><div class="brand-tagline">{{ t('productTagline') }}</div></div>
      <nav v-if="activeProject && !settingsOpen" class="editor-breadcrumbs"><button @click="returnHome">{{ t('home') }}</button><span>/</span><button @click="workspace?.overview()">{{ activeProject?.name }}</button><template v-if="editing"><span>/</span><strong>{{ editorContext.name }}</strong></template></nav><span v-if="activeProject && !settingsOpen" class="editor-save-wrap"><Transition name="studio-status"><span :key="editorContext.status" :class="['editor-save',editorContext.status]">{{ editorContext.status==='saving'?t('saving'):editorContext.status==='failed'?t('saveFailed'):t('saved') }}</span></Transition></span>
      <div class="titlebar-actions"><button v-if="activeProject && !settingsOpen" class="utility-action" :title="t('saveProjectShortcut')" :disabled="saving" @click="saveNow"><Save :size="19" />{{ t('saveProject') }}</button><button ref="settingsButton" type="button" class="utility-action settings-toggle" :aria-pressed="settingsOpen" :title="t('settings')" @click="toggleSettings"><Settings2 :size="19" />{{ t('settings') }}</button><button class="utility-action" @click="notice = t('helpLater')"><HelpCircle :size="19" />{{ t('help') }}</button><span class="titlebar-divider" aria-hidden="true"></span><button class="window-control" :aria-label="t('minimize')" :title="t('minimize')" @click="windowAction('minimize')"><Minus :size="19" /></button><button class="window-control" :aria-label="t('maximize')" :title="t('maximize')" @click="windowAction('toggleMaximize')"><Square :size="16" /></button><button class="window-control close-control" :aria-label="t('close')" :title="t('close')" @click="windowAction('close')"><X :size="20" /></button></div>
    </header>
    <div class="app-content">
    <div class="app-work-area" :inert="settingsOpen">
    <Transition :name="activeProject ? 'project-enter' : 'project-return'" mode="out-in"
      @before-leave="beginScreenSwitch" @after-enter="endScreenSwitch"
      @enter-cancelled="endScreenSwitch" @leave-cancelled="endScreenSwitch">
    <div v-if="!activeProject" class="body-shell">
      <aside class="sidebar"><nav :aria-label="t('mainNavigation')">
        <button :class="['nav-item', { selected: page === 'home' }]" @click="page = 'home'"><Home :size="22" fill="currentColor" />{{ t('home') }}</button>
        <button class="nav-item" @click="creating = true"><Plus :size="24" />{{ t('newProject') }}</button>
        <button class="nav-item" @click="chooseProject"><Folder :size="22" />{{ t('openProject') }}</button>
        <div class="nav-rule"></div>
        <button :class="['nav-item', { selected: page === 'recent' }]" @click="page = 'recent'"><Clock3 :size="22" />{{ t('recentProjects') }}</button>
        <button :class="['nav-item', { selected: page === 'all' }]" @click="page = 'all'"><List :size="22" />{{ t('allProjects') }}</button>
      </nav><div class="sidebar-bottom"><img class="train-watermark" src="/images/sidebar-train.svg" alt="" aria-hidden="true" /><strong>MTR Pack Studio</strong><small>v0.1.0 &nbsp; {{ t('beta') }}</small></div></aside>
      <main class="main-panel"><div class="hero-image"></div><div class="main-scroll" @scroll="closeProjectMenu()">
        <section v-if="page === 'home'" class="welcome"><span class="eyebrow">{{ t('workspaceEyebrow') }}</span><h1>{{ t('welcome') }}</h1><p>{{ t('subtitle') }}</p><div class="quick-actions">
          <button class="quick-card primary" @click="creating = true"><Plus :size="36" /><span><strong>{{ t('newProject') }}</strong><small>{{ t('newHint') }}</small></span><ArrowRight class="quick-arrow" :size="21" /></button>
          <button class="quick-card secondary" @click="chooseProject"><Folder :size="33" /><span><strong>{{ t('openProject') }}</strong><small>{{ t('openHint') }}</small></span><ArrowRight class="quick-arrow" :size="21" /></button>
        </div></section>
        <section class="projects-section"><div class="section-heading"><div><span class="eyebrow">{{ page === 'all' ? t('libraryEyebrow') : t('recentEyebrow') }}</span><h2>{{ page === 'all' ? t('allProjects') : t('recentProjects') }}</h2></div><div class="section-tools"><label class="search-box"><Search :size="18" /><input v-model="query" :placeholder="t('search')" /></label><div class="view-toggle"><button :class="{ active: view === 'grid' }" :aria-label="t('gridView')" @click="view = 'grid'"><Grid2X2 :size="19" /></button><button :class="{ active: view === 'list' }" :aria-label="t('listView')" @click="view = 'list'"><List :size="20" /></button></div></div></div>
          <div v-if="filteredProjects.length" :class="['project-collection', view]">
            <div v-if="view === 'list'" class="list-header"><span>{{ t('name') }}</span><span>{{ t('lastOpened') }}</span><span>{{ t('location') }}</span></div>
            <div v-for="project in filteredProjects" :key="project.path" class="project-row"
              @click="reopenProject(project)" @contextmenu.prevent="showProjectMenu(project.path, $event)">
              <div class="project-identity"><div class="project-thumb"><ProjectArtwork :path="project.path" :revision="project.lastOpened" /></div><div><strong>{{ project.name }}</strong><small>{{ t('pack') }}</small></div></div>
              <span class="project-date">{{ dateLabel(project.lastOpened) }}</span>
              <span class="project-path" :title="displayPath(project.path)">{{ displayPath(project.path) }}</span>
              <div class="row-menu">
                <button :aria-label="t('more')" :aria-expanded="projectMenu?.path === project.path" @click.stop="showProjectMenu(project.path, $event)">
                  <MoreHorizontal :size="20" />
                </button>
              </div>
            </div>
          </div>
          <div v-else class="empty-projects"><FolderOpen :size="36" :stroke-width="1.4" /><strong>{{ query ? t('noMatches') : t('empty') }}</strong><span>{{ query ? t('trySearch') : t('emptyHint') }}</span></div>
        </section><button class="drop-zone" @click="chooseProject"><Folder :size="31" /><span><strong>{{ t('drop') }}</strong><small>{{ t('dropHint') }}</small></span></button>
      </div><footer class="statusbar"><span><Info :size="17" />{{ t('tip') }}</span></footer></main>
    </div>
    <ProjectWorkspace v-else ref="workspace" :key="activeProject.path" :project="activeProject" @back="returnHome" @editor-context="editorContext=$event" />
    </Transition>
    </div>
    <SettingsPage v-if="settingsOpen" @back="toggleSettings" />
    </div>
    <Teleport to="body">
      <div v-if="projectMenu" ref="projectMenuElement" class="menu-popover project-menu" role="group" :aria-label="t('more')"
        @contextmenu.prevent @keydown.esc.stop.prevent="closeProjectMenu(true)">
        <button v-if="isDesktop" type="button" @click="revealProject(projectMenu.path)">{{ t('revealProject') }}</button>
        <button type="button" @click="forgetProject(projectMenu.path)">{{ t('remove') }}</button>
      </div>
    </Teleport>
    <Transition name="studio-dialog"><div v-if="creating" class="modal-scrim"><form class="create-modal" @submit.prevent="submitProject"><div class="modal-head"><div><span class="eyebrow">{{ t('packEyebrow') }}</span><h2>{{ t('create') }}</h2></div><button type="button" class="close-button" @click="creating = false"><X :size="20" /></button></div><label>{{ t('name') }}<input v-model="projectName" autofocus maxlength="80" :placeholder="t('newPlaceholder')" /></label><label>{{ t('projectFile') }}<span class="folder-field"><input v-model="projectFile" :placeholder="t('projectFileHint')" /><button type="button" @click="chooseProjectFile">{{ t('browse') }}</button></span></label><p>{{ t('projectFileHelp') }}</p><div class="modal-actions"><button type="button" class="cancel-button" @click="creating = false">{{ t('cancel') }}</button><button class="create-button" type="submit" :disabled="busy || !projectName.trim()">{{ t('create') }}</button></div></form></div></Transition>
    <div class="screen-veil" :class="{ visible: screenSwitching }" aria-hidden="true"></div>
    <div v-if="busy" class="global-progress"><LoadingProgress :label="t(busyLabel)" /></div>
    <div v-if="notice" class="toast" role="alert">{{ notice }}<button @click="notice = ''"><X :size="16" /></button></div>
  </div>
</template>
<style scoped>
.app-content {position:relative;flex:1;min-height:0;display:flex}
.app-work-area {display:flex;flex:1;min-width:0}
.app-work-area[inert] {visibility:hidden}
.settings-open .titlebar-actions {margin-left:auto}
.titlebar-actions .settings-toggle[aria-pressed="true"] {color:#fff}
.project-menu {position:fixed;z-index:1000;inset:0 auto auto 0}
.project-menu button {display:block;white-space:nowrap;border-radius:6px}
.project-menu button:focus-visible {outline:1px solid #b8bac3;outline-offset:-2px}
.global-progress{position:fixed;z-index:2000;inset:0;display:grid;place-items:center;background:#171b1fe8}
.global-progress :deep(.loading-progress){padding:20px;border:1px solid #ffffff24;border-radius:8px;background:#252a30;box-shadow:0 16px 40px #0007}
.screen-veil{position:fixed;z-index:1500;inset:0;background:var(--studio-bg,#191b1f);opacity:0;pointer-events:none;transition:opacity 80ms ease}
.screen-veil.visible{opacity:1}
@media(prefers-reduced-motion:reduce){.screen-veil{transition:none}}
</style>
