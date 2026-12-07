import type { MaterialBinding, MaterialProperties, ModelLayer, TextureChannel } from './projects'

function updateBinding(
  layer: ModelLayer,
  materialId: string,
  update: (binding: MaterialBinding) => MaterialBinding,
) {
  const index = layer.materialBindings.findIndex(item => item.materialId === materialId)
  if (index < 0) layer.materialBindings.push(update({ materialId }))
  else layer.materialBindings[index] = update(layer.materialBindings[index]!)
}

export function setMaterialProperties(layer: ModelLayer, materialId: string, properties: MaterialProperties) {
  updateBinding(layer, materialId, binding => ({ ...binding, properties }))
}

export function setMaterialTexture(layer: ModelLayer, materialId: string, hash: string, channel?: TextureChannel) {
  updateBinding(layer, materialId, binding => {
    if (!channel) return { ...binding, textureAssetId: hash }
    const properties = { ...binding.properties, maps: { ...binding.properties?.maps, [channel]: hash } }
    // Standard PBR maps multiply the scalar factors in both preview and export.
    // Bind the map at full strength so even a default-zero metalness or emission is visible.
    if (channel === 'metalness' || channel === 'roughness') properties[channel] = 1
    if (channel === 'metalness') delete properties.labReflectance
    if (channel === 'emissive') properties.emissive = [1, 1, 1]
    return { ...binding, properties }
  })
}
