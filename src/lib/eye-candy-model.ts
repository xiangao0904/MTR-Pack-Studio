import type { AssetDefinition, EyeCandyDefinition, ModelLayer } from './projects'

/** Replacing the one model keeps object placement and compatible part/material edits. */
export function replacementEyeCandyModel(document: EyeCandyDefinition, asset: AssetDefinition): ModelLayer {
  const layer = replaceBrowserModelLayer(document.models[0], asset)
  layer.name = asset.name
  layer.partRules = {}
  layer.doorAnimations = undefined
  return layer
}

export function replaceBrowserModelLayer(previous: ModelLayer | undefined, asset: AssetDefinition): ModelLayer {
  if (!previous) return { id: crypto.randomUUID(), name: asset.name, assetId: asset.id, visible: true, flipTextureV: false, materialBindings: [], partRules: {} }
  const layer: ModelLayer = JSON.parse(JSON.stringify(previous))
  const materials = new Set(asset.materials.map(material => material.id))
  const parts = new Set(asset.parts.map(part => part.id))
  layer.assetId = asset.id
  layer.materialBindings = layer.materialBindings.filter(binding => materials.has(binding.materialId))
  layer.hiddenParts = (layer.hiddenParts || []).filter(id => parts.has(id))
  layer.partTransforms = Object.fromEntries(Object.entries(layer.partTransforms || {}).filter(([id]) => parts.has(id)))
  layer.partRenderStages = Object.fromEntries(Object.entries(layer.partRenderStages || {}).filter(([id]) => parts.has(id)))
  layer.partRules = Object.fromEntries(Object.entries(layer.partRules).filter(([id]) => parts.has(id)))
  if (layer.mtr4Parts) layer.mtr4Parts = Object.fromEntries(Object.entries(layer.mtr4Parts).filter(([id]) => parts.has(id)))
  if (layer.doorAnimations) layer.doorAnimations = Object.fromEntries(Object.entries(layer.doorAnimations).filter(([id]) => parts.has(id)))
  return layer
}
