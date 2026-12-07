import { ref } from 'vue'
import { t } from '../i18n'
import { prepareModelImport } from './model-import'
import {
  analyzeModelImport, chooseModelDependency, chooseModelFile, chooseTextureFile, importTextureFile,
  listAssets, listModelAssets, type ModelCatalogItem, type TextureCatalogItem,
} from './projects'

export function chooseModelImport() {
  return prepareModelImport({
    chooseModelFile,
    analyzeModelImport,
    chooseModelDependency,
    unresolvedDependency: name => `${t('missingDependencies')}: ${name}`,
  })
}

export async function chooseTextureImport(beforeImport?: () => Promise<void>) {
  const path = await chooseTextureFile()
  if (!path) return null
  if (beforeImport) await beforeImport()
  return importTextureFile(path)
}

export function useAssetChoices(projectPath: () => string) {
  const models = ref<ModelCatalogItem[]>([])
  const textures = ref<TextureCatalogItem[]>([])
  const loading = ref(false)
  let latest = 0

  async function load(kind: 'model' | 'texture') {
    const request = ++latest
    loading.value = true
    try {
      if (kind === 'model') {
        const items = await listModelAssets(projectPath())
        if (request !== latest) return false
        models.value = items
      } else {
        const catalog = await listAssets(projectPath())
        if (request !== latest) return false
        textures.value = catalog.textures
      }
      return true
    } catch (cause) {
      if (request !== latest) return false
      throw cause
    } finally {
      if (request === latest) loading.value = false
    }
  }

  return { models, textures, loading, load }
}
