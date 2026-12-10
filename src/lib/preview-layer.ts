import type { AssetDefinition, MaterialBinding, ModelLayer, ModelTransform, RenderStage } from './projects'
import type { Mtr4Part } from './mtr4-vehicle'

export interface PreviewLayer {
  key: string
  assetId: string
  layerId: string
  carriageId: string
  visible: boolean
  z: number
  reversed: boolean
  bogieOffset: number
  flipV: boolean
  legacyUvCorrection?: boolean
  hiddenParts: string[]
  bindings: MaterialBinding[]
  transform?: ModelTransform
  modelOffset?: ModelTransform['translation']
  partTransforms?: Record<string, ModelTransform>
  renderStage?: RenderStage
  partRenderStages?: Record<string, RenderStage>
  specialParts?: Record<string, Mtr4Part>
  nativePartModel?: boolean
}

export interface PreviewPoseInput {
  transform?: ModelTransform
  modelOffset?: ModelTransform['translation']
  partTransforms?: Record<string, ModelTransform>
}

export interface ModelPose {
  translation: ModelTransform['translation']
  scale: ModelTransform['scale']
  rotation: [ModelTransform['rotation'], ModelTransform['rotation'], ModelTransform['rotation']]
}

export interface PreviewPose {
  layer: ModelPose
  parts: Record<string, ModelPose>
}

interface LayerInstance {
  key: string
  carriageId: string
  z?: number
  reversed?: boolean
  bogieOffset?: number
  hiddenByPlacement?: string[]
}

export function toPreviewLayer(
  layer: ModelLayer,
  instance: LayerInstance,
  asset?: Pick<AssetDefinition, 'legacyUvCorrection'>,
): PreviewLayer {
  return {
    key: instance.key,
    assetId: layer.assetId,
    layerId: layer.id,
    carriageId: instance.carriageId,
    visible: layer.visible,
    z: instance.z ?? 0,
    reversed: instance.reversed ?? false,
    bogieOffset: instance.bogieOffset ?? 0,
    flipV: layer.flipTextureV,
    legacyUvCorrection: asset?.legacyUvCorrection,
    hiddenParts: [...(layer.hiddenParts ?? []), ...(instance.hiddenByPlacement ?? [])],
    bindings: layer.materialBindings,
    transform: layer.transform,
    partTransforms: layer.partTransforms,
    renderStage: layer.renderStage,
    partRenderStages: layer.partRenderStages,
  }
}
