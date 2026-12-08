use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::domain::ModelTransform;

/// Convert an editor carriage offset to the pack's reflected X coordinate frame.
pub(crate) fn carriage_translation([x, y, z]: [f32; 3]) -> [f32; 3] {
    [-x, y, z]
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelPose {
    pub translation: [f32; 3],
    pub scale: [f32; 3],
    // Column-major rotation basis, matching Three.js Matrix3 storage.
    rotation: [[f32; 3]; 3],
}

impl ModelPose {
    pub(crate) fn new(transform: &ModelTransform, model_offset: [f32; 3]) -> Result<Self, String> {
        transform.validate()?;
        let offset = carriage_translation(model_offset);
        let translation = std::array::from_fn(|axis| transform.translation[axis] + offset[axis]);
        if translation.iter().any(|value| !value.is_finite()) {
            return Err("Model offset exceeds supported coordinate range.".into());
        }
        // Euler XYZ composes Rx * Ry * Rz, so local vectors rotate around Z first.
        let [(sx, cx), (sy, cy), (sz, cz)] = transform.rotation.map(f32::sin_cos);
        let rotation = [
            [cy * cz, sx * sy * cz + cx * sz, sx * sz - cx * sy * cz],
            [-cy * sz, cx * cz - sx * sy * sz, sx * cz + cx * sy * sz],
            [sy, -sx * cy, cx * cy],
        ];
        Ok(Self {
            translation,
            scale: transform.scale,
            rotation,
        })
    }

    pub(crate) fn rotate(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let [first, second, third] = self.rotation;
        std::array::from_fn(|axis| first[axis] * x + second[axis] * y + third[axis] * z)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreviewPoseInput {
    #[serde(default)]
    transform: ModelTransform,
    #[serde(default)]
    model_offset: [f32; 3],
    #[serde(default)]
    part_transforms: BTreeMap<String, ModelTransform>,
}

#[derive(Serialize)]
pub(crate) struct PreviewPose {
    layer: ModelPose,
    parts: BTreeMap<String, ModelPose>,
}

pub(crate) fn resolve_preview_pose(input: PreviewPoseInput) -> Result<PreviewPose, String> {
    let layer = ModelPose::new(&input.transform, input.model_offset)?;
    let parts = input
        .part_transforms
        .into_iter()
        .map(|(id, transform)| Ok((id, ModelPose::new(&transform, [0.0; 3])?)))
        .collect::<Result<_, String>>()?;
    Ok(PreviewPose { layer, parts })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preview_pose_applies_carriage_offset_to_the_layer_and_keeps_parts_local() {
        let input = serde_json::from_value(json!({
            "modelOffset": [1.0, 2.0, 3.0],
            "transform": { "translation": [4.0, 5.0, 6.0] },
            "partTransforms": { "cab": { "translation": [3.0, 2.0, 1.0] } },
        }))
        .unwrap();
        let pose = serde_json::to_value(resolve_preview_pose(input).unwrap()).unwrap();
        assert_eq!(pose["layer"]["translation"], json!([3.0, 7.0, 9.0]));
        assert_eq!(pose["parts"]["cab"]["translation"], json!([3.0, 2.0, 1.0]));
        assert_eq!(
            pose["layer"]["rotation"],
            json!([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
        );
    }
}
