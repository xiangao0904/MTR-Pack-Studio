use crate::{
    container::Container,
    content::load_for_export,
    domain::{AssetDefinition, CarriageDefinition, DoorAnimation, ModelLayer, ModelTransform, EyeCandyDefinition, RailDefinition, RenderStage, SignDefinition, PartKind, TrainDefinition},
    model::{ModelDocument, ModelMaterial, ModelPart},
    domain::InterCarModel,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Write,
    path::Path,
};

const MTR4_MANIFEST: &str = "assets/mtr/mtr_custom_resources.json";

const NTE_EXTERIOR_TRANSLUCENCY_REQUIRES_OBJ: &str =
    "Exterior translucency requires OBJ export for MTR 3 + NTE.";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptions {
    pub target: String,
    pub minecraft_version: String,
    #[serde(default)]
    pub model_format: String,
    #[serde(default)]
    pub only_visible: bool,
    #[serde(default)]
    pub bbmodel_format: String,
    #[serde(default)]
    pub mtr4_mesh_regions: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationIssue {
    pub severity: String,
    pub message: String,
    pub train_id: Option<String>,
    pub rail_id: Option<String>,
    pub sign_id: Option<String>,
    pub eye_candy_id: Option<String>,
    pub carriage_id: Option<String>,
    pub layer_id: Option<String>,
    pub field: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReport {
    pub path: String,
    pub file_count: usize,
    pub warnings: Vec<ValidationIssue>,
}

pub fn load_trains(container: &mut Container) -> Result<Vec<TrainDefinition>, String> {
    load_for_export(container)
}

pub fn train_uses_bbmodels(container: &mut Container, train: &TrainDefinition, only_visible: bool) -> bool {
    train.carriages.iter().flat_map(CarriageDefinition::model_layers)
        .filter(|layer| !only_visible || layer.visible)
        .any(|layer| crate::read_asset(container, &layer.asset_id).is_ok_and(|asset| asset.source_format == crate::domain::ModelFormat::Bbmodel && (!only_visible || asset.parts.iter().any(|part|!layer.hidden_parts.contains(&part.id)))))
}

fn load_asset(
    container: &mut Container,
    id: &str,
) -> Result<(AssetDefinition, ModelDocument), String> {
    let asset_hash = container
        .index
        .assets
        .get(id)
        .cloned()
        .ok_or_else(|| format!("Model asset {id} is missing."))?;
    let asset: AssetDefinition =
        serde_json::from_slice(&container.read_blob(&asset_hash)?).map_err(|e| e.to_string())?;
    let mut document = crate::read_model_document(container, &asset)?;
    crate::resolve_model_uv_origin(container, &asset, &mut document)?;
    Ok((asset, document))
}

pub fn validate(
    container: &mut Container,
    options: &ExportOptions,
) -> Result<Vec<ValidationIssue>, String> {
    let trains = load_trains(container)?;
    let rails = load_rails(container)?;
    let eye_candies = load_eye_candies(container)?;
    let mut issues = Vec::new();
    let signs = load_for_export::<SignDefinition>(container)?;
    validate_signs(container, &signs, options, &mut issues);
    let mut ids = BTreeSet::new();
    if !valid_id(&container.index.namespace) {
        issue(
            &mut issues,
            "error",
            "Project namespace contains unsupported characters.",
            None,
            None,
            Some("namespace"),
        );
    }
    if !matches!(options.target.as_str(), "mtr4" | "mtr3_nte") {
        issue(
            &mut issues,
            "error",
            "Choose an export target.",
            None,
            None,
            Some("target"),
        );
    }
    if pack_format(&options.target, &options.minecraft_version).is_none() {
        issue(
            &mut issues,
            "error",
            "The selected Minecraft version is not supported for this target.",
            None,
            None,
            Some("minecraftVersion"),
        );
    }
    if options.target == "mtr4" && !matches!(options.model_format.as_str(), "obj" | "mqo") {
        issue(
            &mut issues,
            "error",
            "MTR 4 model format must be OBJ or MQO.",
            None,
            None,
            Some("modelFormat"),
        );
    }
    if !matches!(options.bbmodel_format.as_str(), "" | "obj" | "bbmodel") {
        issue(&mut issues, "error", "BBMODEL export format must be BBMODEL or OBJ.", None, None, Some("bbmodelFormat"));
    }
    if trains.is_empty() && rails.is_empty() && eye_candies.is_empty() && signs.is_empty() {
        issue(
            &mut issues,
            "error",
            "Create at least one train, rail, eye candy, or sign before exporting.",
            None,
            None,
            None,
        );
    }
    for train in &trains {
        if train.color.len() != 6 || !train.color.chars().all(|c| c.is_ascii_hexdigit()) {
            issue(
                &mut issues,
                "error",
                "Train color must contain six hexadecimal digits.",
                Some(&train.id),
                None,
                Some("color"),
            );
        }
        if !valid_id(&train.export_id) {
            issue(
                &mut issues,
                "error",
                "Train export ID is invalid.",
                Some(&train.id),
                None,
                Some("exportId"),
            );
        }
        if !ids.insert(train.export_id.clone()) {
            issue(
                &mut issues,
                "error",
                "Train export IDs must be unique.",
                Some(&train.id),
                None,
                Some("exportId"),
            );
        }
        if train.carriages.is_empty() {
            issue(
                &mut issues,
                "error",
                "Train has no carriages.",
                Some(&train.id),
                None,
                Some("carriages"),
            );
        }
        let native_mtr3 = options.target == "mtr3_nte" && options.bbmodel_format == "bbmodel" && train_uses_bbmodels(container, train, options.only_visible);
        let mut legacy_door_travels = BTreeSet::new();
        let mut native_atlas_height = 0u32;
        let mut carriage_ids = BTreeSet::new();
        let first_length = train.carriages.first().map(|value| value.length);
        let first_width = train.carriages.first().map(|value| value.width);
        if options.target == "mtr3_nte" && train.mtr3_base_train_type.trim().is_empty() {
            issue(
                &mut issues,
                "error",
                "Choose an MTR 3 base train type.",
                Some(&train.id),
                None,
                Some("mtr3BaseTrainType"),
            );
        }
        for carriage in &train.carriages {
            if !carriage_ids.insert(carriage.export_id.clone()) {
                issue(
                    &mut issues,
                    "error",
                    "Carriage export IDs must be unique within a train.",
                    Some(&train.id),
                    Some(&carriage.id),
                    Some("exportId"),
                );
            }
            for (field, value, positive) in [
                ("length", carriage.length, true),
                ("width", carriage.width, true),
                ("couplingPadding1", carriage.coupling_padding_1, false),
                ("couplingPadding2", carriage.coupling_padding_2, false),
            ] {
                if !value.is_finite() || value < 0.0 || (positive && value == 0.0) {
                    issue(
                        &mut issues,
                        "error",
                        "Dimensions must be finite and positive; coupling padding may be zero.",
                        Some(&train.id),
                        Some(&carriage.id),
                        Some(field),
                    );
                }
            }
            if !carriage.bogie_1_position.is_finite() || !carriage.bogie_2_position.is_finite() {
                issue(
                    &mut issues,
                    "error",
                    "Bogie positions must be finite.",
                    Some(&train.id),
                    Some(&carriage.id),
                    Some("bogie1Position"),
                );
            }
            if options.target == "mtr3_nte"
                && (carriage.end_1.gangway
                    || carriage.end_2.gangway
                    || carriage.end_1.barrier
                    || carriage.end_2.barrier
                    || carriage.coupling_padding_1 != 0.0
                    || carriage.coupling_padding_2 != 0.0)
            {
                issue(&mut issues,"error","MTR 3 cannot represent per-carriage gangways, barriers or coupling padding. Model these explicitly or export to MTR 4.",Some(&train.id),Some(&carriage.id),Some("mtr3Compatibility"));
            }
            if !valid_id(&carriage.export_id) {
                issue(
                    &mut issues,
                    "error",
                    "Carriage export ID is invalid.",
                    Some(&train.id),
                    Some(&carriage.id),
                    Some("exportId"),
                );
            }
            let has_visible_body = carriage
                .body_models
                .iter()
                .filter(|layer| !options.only_visible || layer.visible)
                .any(|layer| {
                    load_asset(container, &layer.asset_id).is_ok_and(|(_, document)| {
                        document.parts.iter().any(|part| {
                            !options.only_visible || !layer.hidden_parts.contains(&part.id)
                        })
                    })
                });
            if !has_visible_body {
                issue(
                    &mut issues,
                    "error",
                    "Include at least one body model part for this carriage before exporting.",
                    Some(&train.id),
                    Some(&carriage.id),
                    Some("bodyModels"),
                );
            }
            if options.target == "mtr3_nte"
                && first_length.is_some_and(|length| (length - carriage.length).abs() > 0.001)
            {
                issue(
                    &mut issues,
                    "error",
                    "MTR 3 requires every carriage in a train to use the same length.",
                    Some(&train.id),
                    Some(&carriage.id),
                    Some("length"),
                );
            }
            if options.target == "mtr3_nte"
                && first_width.is_some_and(|width| (width - carriage.width).abs() > 0.001)
            {
                issue(
                    &mut issues,
                    "error",
                    "MTR 3 requires every carriage in a train to use the same width.",
                    Some(&train.id),
                    Some(&carriage.id),
                    Some("width"),
                );
            }
            if options.target == "mtr3_nte" {
                if let Err(error) = carriage.placement.expressions() {
                    issue(
                        &mut issues,
                        "error",
                        &error,
                        Some(&train.id),
                        Some(&carriage.id),
                        Some("placement"),
                    );
                }
            }
            for layer in carriage.model_layers()
            {
                if options.only_visible && !layer.visible {
                    continue;
                }
                let mut errors: Vec<(String, String)> = Vec::new();
                if let Err(error) = layer.transform.validate() {
                    errors.push(("transform".into(), error));
                }
                for (part_id, transform) in &layer.part_transforms {
                    if let Err(error) = transform.validate() {
                        errors.push((format!("partTransforms.{part_id}"), error));
                    }
                }
                let has_mtr4_settings = !layer.mtr4_parts.is_empty() || layer.gangway.is_some() || layer.barrier.is_some();
                if options.target != "mtr4" && has_mtr4_settings {
                    errors.push(("models.mtr4Settings".into(), "Part behavior and inter-car model settings require MTR 4 export.".into()));
                }
                for model in layer.gangway.iter().chain(layer.barrier.iter()) {
                    if !valid_inter_car_model(container, model) {
                        errors.push(("models.interCar".into(), "Enter valid dimensions and textures for the inter-car model.".into()));
                    }
                }
                match load_asset(container, &layer.asset_id) {
                    Err(error) => errors.push(("models".into(), error)),
                    Ok((asset, document)) => {
                        let native_mtr4 = options.target == "mtr4" && options.bbmodel_format == "bbmodel"
                            && asset.source_format == crate::domain::ModelFormat::Bbmodel;
                        if options.target == "mtr4" {
                            let body = carriage.body_models.iter().any(|body_layer| body_layer.id == layer.id);
                            validate_mtr4_part_kinds(layer, &document, options, body, native_mtr4, &mut errors);
                        }
                        if options.bbmodel_format == "bbmodel" {
                            if asset.source_format == crate::domain::ModelFormat::Bbmodel {
                                let native_check = (|| {
                                    let mut filtered = document.clone(); apply_layer_edits(&mut filtered, layer, options.only_visible)?;
                                    crate::bbmodel::native_model(&container.read_blob(&asset.source_hash)?, &filtered.parts, layer, options.target == "mtr3_nte")
                                })();
                                if let Err(error) = native_check { errors.push(("models".into(),error)); }
                                if options.target == "mtr3_nte" && document.parts.iter().any(|part|!options.only_visible || !layer.hidden_parts.contains(&part.id)) {
                                    let size=(|| {let source:Value=serde_json::from_slice(&container.read_blob(&asset.source_hash)?).map_err(|e|e.to_string())?;crate::bbmodel::resolution(&source)})();
                                    if let Ok(size)=size {native_atlas_height=native_atlas_height.saturating_add(size[1]);if native_atlas_height>8192{errors.push(("models".into(),"The native BBMODEL texture atlas exceeds 8192 pixels. Choose OBJ for this train.".into()));}}
                                }
                            } else if native_mtr3 {
                                errors.push(("models".into(),"MTR 3 native BBMODEL trains require every exported layer to use BBMODEL. Choose OBJ for a mixed-format train.".into()));
                            }
                        }
                        if document.parts.is_empty() {
                            errors.push((
                                "models".into(),
                                "Model contains no renderable geometry.".into(),
                            ));
                        }
                        let mut effective = document.clone();
                        if let Err(error) =
                            apply_layer_edits(&mut effective, layer, options.only_visible)
                        {
                            errors.push(("transform".into(), error));
                        }
                        if native_mtr3
                            && effective.parts.iter().any(|part| layer.render_stage_for(&part.id).mtr3().is_none())
                        {
                            errors.push(("models.renderStage.nteRequiresObj".into(), NTE_EXTERIOR_TRANSLUCENCY_REQUIRES_OBJ.into()));
                        }
                        for (id, door) in &layer.door_animations {
                            if options.target == "mtr3_nte" && !door.mtr3_enabled {
                                continue;
                            }
                            if let Err(error) = door.validate() {
                                errors.push(("models.doorAnimations".into(), error));
                                continue;
                            }
                            if !document.parts.iter().any(|part| &part.id == id) {
                                errors.push(("models.doorAnimations".into(), format!("Door animation references missing model part {id}.")));
                            } else if options.target == "mtr3_nte" && door.mtr3_offset() != "none"
                                && effective.parts.iter().any(|part| &part.id == id)
                            {
                                legacy_door_travels.insert(door.mtr3_travel());
                            }
                        }
                        for part in &effective.parts {
                            if part.positions.is_empty()
                                || part.indices.is_empty()
                                || part.indices.len() % 3 != 0
                                || (!part.normals.is_empty()
                                    && part.normals.len() != part.positions.len())
                                || (!part.texcoords.is_empty()
                                    && part.texcoords.len() != part.positions.len())
                                || part
                                    .indices
                                    .iter()
                                    .any(|i| *i as usize >= part.positions.len())
                                || part
                                    .positions
                                    .iter()
                                    .flatten()
                                    .chain(part.normals.iter().flatten())
                                    .chain(part.texcoords.iter().flatten())
                                    .any(|v| !v.is_finite())
                            {
                                errors.push((
                                    "models".into(),
                                    format!(
                                        "Part {} contains invalid or empty mesh data.",
                                        part.name
                                    ),
                                ));
                            }
                            if part
                                .material
                                .is_some_and(|index| index >= document.materials.len())
                            {
                                errors.push((
                                    "materialBindings".into(),
                                    format!("Part {} references a missing material.", part.name),
                                ));
                            }
                        }
                        for binding in &layer.material_bindings {
                            if !document
                                .materials
                                .iter()
                                .any(|m| m.id == binding.material_id)
                            {
                                errors.push((
                                    "materialBindings".into(),
                                    format!("Unknown material binding: {}", binding.material_id),
                                ));
                            }
                        }
                        for material in &effective.materials {
                            if material.color.iter().any(|v| !v.is_finite()) {
                                errors.push((
                                    "materialBindings".into(),
                                    format!("Material {} has an invalid color.", material.name),
                                ));
                            }
                            if let Err(error) =
                                pbr_texture_bundle(container, &asset, Some(material), layer, false)
                            {
                                errors.push((
                                    "materialBindings".into(),
                                    format!("{}: {error}", material.name),
                                ));
                            }
                        }
                        if options.target == "mtr3_nte" {
                            for (part_id, rule) in &layer.part_rules {
                                if options.only_visible && layer.hidden_parts.contains(part_id) {
                                    continue;
                                }
                                if !document.parts.iter().any(|p| &p.id == part_id) {
                                    errors.push((
                                        format!("partRules.{part_id}"),
                                        format!(
                                            "Placement rule references missing part {part_id}."
                                        ),
                                    ));
                                }
                                if let Err(error) = rule.expressions() {
                                    errors.push((format!("partRules.{part_id}"), error));
                                }
                            }
                        }
                    }
                }
                for (field, message) in errors {
                    issues.push(ValidationIssue {
                        severity: "error".into(),
                        message,
                        train_id: Some(train.id.clone()),
                        rail_id: None, sign_id: None,
                        eye_candy_id: None,
                        carriage_id: Some(carriage.id.clone()),
                        layer_id: Some(layer.id.clone()),
                        field: Some(field),
                    });
                }
            }
        }
        if !legacy_door_travels.is_empty() {
            let (message, field) = if legacy_door_travels.len() > 1 {
                ("MTR 3 uses the base train's door animation and the longest configured travel for all doors.", "models.doorAnimations.mtr3SharedTravel")
            } else {
                ("MTR 3 uses the base train's door animation and rounds the travel to whole model pixels.", "models.doorAnimations.mtr3BaseAnimation")
            };
            issue(&mut issues, "warning", message, Some(&train.id), None, Some(field));
        }
    }
    validate_rails(container, &rails, options, &mut issues);
    validate_eye_candies(container, &eye_candies, options, &mut issues);
    Ok(issues)
}

pub fn export(
    container: &mut Container,
    path: &Path,
    options: &ExportOptions,
) -> Result<ExportReport, String> {
    let issues = validate(container, options)?;
    if issues.iter().any(|item| item.severity == "error") {
        return Err("Resolve the export validation errors before creating the pack.".into());
    }
    let trains = load_trains(container)?;
    let mut files = BTreeMap::new();
    files.insert("pack.mcmeta".into(), pretty(&json!({"pack":{"pack_format":pack_format(&options.target,&options.minecraft_version).unwrap(),"description":format!("{} — exported by MTR Pack Studio",container.index.name)}}))?);
    if let Some(hash) = container.index.cover_hash.clone() {
        files.insert(
            "pack.png".into(),
            crate::normalize_png(&container.read_blob(&hash)?)?,
        );
    }
    if options.target == "mtr4" {
        build_mtr4(
            container,
            &trains,
            &container.index.namespace.clone(),
            &options.model_format,
            &options.bbmodel_format,
            options.only_visible,
            &mut files,
        )?;
    } else {
        build_mtr3(
            container,
            &trains,
            &container.index.namespace.clone(),
            options.only_visible,
            &options.bbmodel_format,
            &mut files,
        )?;
    }
    build_rails(container, options, &mut files)?;
    build_eye_candies(container, options, &mut files)?;
    if options.target == "mtr4" { build_signs(container, &mut files)?; }
    write_zip(path, &files)?;
    Ok(ExportReport {
        path: path.to_string_lossy().into_owned(),
        file_count: files.len(),
        warnings: issues
            .into_iter()
            .filter(|item| item.severity == "warning")
            .collect(),
    })
}

fn build_mtr4(
    container: &mut Container,
    trains: &[TrainDefinition],
    namespace: &str,
    format: &str,
    bbmodel_format: &str,
    only_visible: bool,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let mut vehicles = Vec::new();
    let mut shared_tags: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for train in trains {
        for carriage in &train.carriages {
            if let Some(id) = carriage.shared_id.as_deref() {
                let tags = shared_tags.entry(id).or_default();
                tags.extend(train.tags.iter().cloned());
                tags.push(format!("family:{}", train.export_id));
                tags.push(format!("type:{}", carriage.export_id));
            }
        }
    }
    for train in trains {
        for carriage in &train.carriages {
            let (base, mut tags) = if let Some(id) = carriage.shared_id.as_deref() {
                let Some(tags) = shared_tags.remove(id) else { continue; };
                let hash = blake3::hash(id.as_bytes()).to_hex();
                (format!("shared_carriage_{}", &hash[..20]), tags)
            } else {
                let mut tags = train.tags.clone();
                tags.push(format!("family:{}", train.export_id));
                tags.push(format!("type:{}", carriage.export_id));
                (export_base(&train.export_id, &carriage.export_id), tags)
            };
            let models = write_mtr4_layers(
                container,
                namespace,
                &base,
                "body",
                &carriage.body_models,
                carriage.model_offset,
                format,
                bbmodel_format,
                only_visible,
                files,
            )?;
            let bogie1 = write_mtr4_layers(
                container,
                namespace,
                &base,
                "bogie1",
                &carriage.bogie_1_models,
                carriage.model_offset,
                format,
                bbmodel_format,
                only_visible,
                files,
            )?;
            let bogie2 = write_mtr4_layers(
                container,
                namespace,
                &base,
                "bogie2",
                &carriage.bogie_2_models,
                carriage.model_offset,
                format,
                bbmodel_format,
                only_visible,
                files,
            )?;
            tags.sort();
            tags.dedup();
            vehicles.push(json!({"id":format!("{}:{}",namespace,base),"name":format!("{} — {}",train.name,carriage.name),"color":train.color,"transportMode":"TRAIN","length":carriage.length,"width":carriage.width,"bogie1Position":carriage.bogie_1_position,"bogie2Position":carriage.bogie_2_position,"couplingPadding1":carriage.coupling_padding_1,"couplingPadding2":carriage.coupling_padding_2,"description":train.description,"wikipediaArticle":"","tags":tags,"models":models,"bogie1Models":bogie1,"bogie2Models":bogie2,"hasGangway1":carriage.end_1.gangway,"hasGangway2":carriage.end_2.gangway,"hasBarrier1":carriage.end_1.barrier,"hasBarrier2":carriage.end_2.barrier,"legacyRiderOffset":0,"bveSoundBaseResource":"","legacySpeedSoundBaseResource":"","legacySpeedSoundCount":1,"legacyUseAccelerationSoundsWhenCoasting":false,"legacyConstantPlaybackSpeed":false,"legacyDoorSoundBaseResource":"","legacyDoorCloseSoundTime":0}));
        }
    }
    files.insert(
        MTR4_MANIFEST.into(),
        pretty(&json!({"vehicles":vehicles}))?,
    );
    Ok(())
}

fn build_mtr3_bbmodel(container:&mut Container,train:&TrainDefinition,namespace:&str,only_visible:bool,custom:&mut serde_json::Map<String,Value>,files:&mut BTreeMap<String,Vec<u8>>) -> Result<(),String> {
    let mut chunks=Vec::new();let mut has_pbr=false;let mut property_parts=Vec::new();let(mut width,mut height)=(1u32,0u32);
    let mut door_max = 0;
    for carriage in &train.carriages {
        let (white,black)=carriage.placement.expressions()?;
        for (layers,z) in [(&carriage.body_models,0.0),(&carriage.bogie_1_models,carriage.bogie_1_position),(&carriage.bogie_2_models,carriage.bogie_2_position)] {
            for layer in layers.iter().filter(|l|!only_visible||l.visible) {
                let(asset,mut document)=load_asset(container,&layer.asset_id)?;apply_layer_edits(&mut document,layer,only_visible)?;
                if document.parts.is_empty(){continue;}
                let identity=export_base(&train.id,&format!("{}:{}",carriage.id,layer.id));name_parts(&mut document,&identity);
                let mut model=crate::bbmodel::native_model(&container.read_blob(&asset.source_hash)?,&document.parts,layer,true)?;
                let size=crate::bbmodel::resolution(&model)?;
                if height.checked_add(size[1]).is_none_or(|v|v>8192){return Err("The native BBMODEL texture atlas exceeds 8192 pixels. Choose OBJ for this train.".into());}
                let (texture,lab)=pbr_texture_bundle(container,&asset,document.materials.first(),layer,true)?;
                has_pbr |= lab.is_some();
                let image=image::load_from_memory(&texture).map_err(|e|e.to_string())?.resize_exact(size[0],size[1],image::imageops::FilterType::Nearest).to_rgba8();
                crate::bbmodel::translate_model(&mut model, carriage.model_offset)?;
                crate::bbmodel::shift_model(&mut model,z,height,&identity)?;
                for part in &document.parts {
                    let(white,black)=if let Some(rule)=layer.part_rules.get(&part.id){rule.expressions()?}else{(white.clone(),black.clone())};
                    let door = layer.door_animations.get(&part.id).filter(|door| door.mtr3_enabled);
                    if let Some(door) = door { door_max = door_max.max(door.mtr3_travel()); }
                    property_parts.push(mtr3_part(safe_name(&part.name),&white,&black,layer.render_stage_for(&part.id),door)?);
                }
                let lab=lab.map(|maps|maps.into_iter().map(|b|Ok(image::imageops::resize(&crate::lab_pbr::decode(&b)?,size[0],size[1],image::imageops::FilterType::Nearest))).collect::<Result<Vec<_>,String>>()).transpose()?;
                chunks.push((model,image,lab,height));width=width.max(size[0]);height+=size[1];
            }
        }
    }
    let mut atlas=image::RgbaImage::new(width,height.max(1));let mut elements=Vec::new();let mut outliner=Vec::new();
    let mut normal_atlas=image::RgbaImage::from_pixel(width,height.max(1),image::Rgba([128,128,255,255]));
    let mut spec_atlas=image::RgbaImage::from_pixel(width,height.max(1),image::Rgba([51,crate::lab_pbr::DEFAULT_F0,0,0]));
    for(mut model,image,lab,y) in chunks { if let Some(lab)=lab {image::imageops::replace(&mut normal_atlas,&lab[0],0,y as i64);image::imageops::replace(&mut spec_atlas,&lab[1],0,y as i64);} image::imageops::overlay(&mut atlas,&image,0,y as i64);elements.extend(model["elements"].as_array_mut().ok_or("Missing native elements")?.drain(..));outliner.extend(model["outliner"].as_array_mut().ok_or("Missing native groups")?.drain(..)); }
    let mut bytes=std::io::Cursor::new(Vec::new());image::DynamicImage::ImageRgba8(atlas).write_to(&mut bytes,image::ImageFormat::Png).map_err(|e|e.to_string())?;
    let lab=if has_pbr {Some([crate::lab_pbr::png(&normal_atlas)?,crate::lab_pbr::png(&spec_atlas)?])}else{None};
    let name=store_texture_bundle(files,&format!("assets/{namespace}/textures/vehicle"),bytes.into_inner(),lab)?;
    let texture_path=format!("textures/vehicle/{name}");
    let base=export_base(&train.export_id,"native_bbmodel");
    files.insert(format!("assets/{namespace}/models/vehicle/{base}.bbmodel"),pretty(&json!({"meta":{"format_version":"4.10","model_format":"modded_entity","box_uv":true},"resolution":{"width":width,"height":height.max(1)},"elements":elements,"outliner":outliner,"textures":[{"id":"0","name":texture_path.rsplit('/').next().unwrap(),"relative_path":format!("../../{texture_path}")}],"animations":[]}))?);
    files.insert(format!("assets/{namespace}/properties/vehicle/{base}.json"),pretty(&json!({"transport_mode":"train","length":train.carriages[0].length,"width":train.carriages[0].width,"door_max":door_max,"parts":property_parts}))?);
    custom.insert(train.export_id.clone(),json!({"name":train.name,"description":train.description,"color":train.color,"base_train_type":train.mtr3_base_train_type,"model":format!("{namespace}:models/vehicle/{base}.bbmodel"),"model_properties":format!("{namespace}:properties/vehicle/{base}.json"),"texture_id":format!("{namespace}:{texture_path}"),"flipV":false}));
    Ok(())
}

fn write_mtr4_layers(
    container: &mut Container,
    namespace: &str,
    base: &str,
    slot: &str,
    layers: &[ModelLayer],
    model_offset: [f32; 3],
    format: &str,
    bbmodel_format: &str,
    only_visible: bool,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<Vec<Value>, String> {
    let mut output = Vec::new();
    for (layer_index, layer) in layers
        .iter()
        .enumerate()
        .filter(|(_, layer)| !only_visible || layer.visible)
    {
        let (asset, mut document) = load_asset(container, &layer.asset_id)?;
        apply_layer_edits(&mut document, layer, only_visible)?;
        name_parts(&mut document, &layer.id);
        if asset.source_format == crate::domain::ModelFormat::Bbmodel && bbmodel_format == "bbmodel" {
            if document.parts.is_empty() { continue; }
            let suffix = format!("{base}_{slot}_{layer_index}_bbmodel");
            let mut native = crate::bbmodel::native_model(&container.read_blob(&asset.source_hash)?, &document.parts, layer, false)?;
            crate::bbmodel::translate_model(&mut native, model_offset)?;
            let (bytes,maps)=pbr_texture_bundle(container,&asset,document.materials.first(),layer,true)?;
            let name=store_texture_bundle(files,&format!("assets/{namespace}/textures/vehicle"),bytes,maps)?;
            let texture_path = format!("textures/vehicle/{name}");
            native["textures"]=json!([{"id":"0","name":texture_path.rsplit('/').next().unwrap(),"relative_path":format!("../../{texture_path}")}]);
            files.insert(format!("assets/{namespace}/models/vehicle/{suffix}.bbmodel"), pretty(&native)?);
            write_mtr4_properties(container, &document, layer, namespace, &suffix, true, files)?;
            output.push(json!({"modelResource":format!("{namespace}:models/vehicle/{suffix}.bbmodel"),"textureResource":format!("{namespace}:{texture_path}"),"modelPropertiesResource":format!("{namespace}:properties/vehicle/{suffix}.json"),"positionDefinitionsResource":format!("{namespace}:properties/definition/{suffix}.json"),"flipTextureV":false}));
            continue;
        }
        let format = if asset.source_format == crate::domain::ModelFormat::Bbmodel && bbmodel_format == "obj" { "obj" } else { format };
        for part in &mut document.parts {
            translate_carriage_part(part, model_offset, 0.0)?;
        }
        let groups = material_groups(&document);
        let mut first_group = true;
        for (group_index, mut parts) in groups {
            let group_name = group_index
                .map(|value| value.to_string())
                .unwrap_or_else(|| "default".into());
            let suffix = format!("{base}_{slot}_{layer_index}_{group_name}");
            for part in &mut parts {
                part.material = Some(0);
            }
            let filtered = ModelDocument {
                parts,
                materials: vec![ModelMaterial {
                    id: "material".into(),
                    name: "Material".into(),
                    color: [1.0; 4],
                    texture: None,
                    properties: Default::default(),
                }],
                warnings: Vec::new(),
                uv_origin_top_left: document.uv_origin_top_left,
            };
            let extension = if format == "mqo" { "mqo" } else { "obj" };
            let model_path = format!("assets/{namespace}/models/vehicle/{suffix}.{extension}");
            if format == "mqo" {
                files.insert(model_path, write_mqo(&filtered).into_bytes());
            } else {
                files.insert(
                    model_path,
                    write_obj(&filtered, &format!("{suffix}.mtl")).into_bytes(),
                );
                files.insert(
                    format!("assets/{namespace}/models/vehicle/{suffix}.mtl"),
                    write_mtl_single(&filtered, "default.png").into_bytes(),
                );
            }
            let material = group_index.and_then(|index| document.materials.get(index));
            let texture_resource = write_texture(
                container, &asset, material, namespace, &suffix, layer, files,
            )?;
            write_mtr4_properties(container, &filtered, layer, namespace, &suffix, first_group, files)?;
            first_group = false;
            output.push(json!({"modelResource":format!("{namespace}:models/vehicle/{suffix}.{extension}"),"textureResource":texture_resource,"modelPropertiesResource":format!("{namespace}:properties/vehicle/{suffix}.json"),"positionDefinitionsResource":format!("{namespace}:properties/definition/{suffix}.json"),"flipTextureV":document.flip_v(layer.flip_texture_v)}));
        }
    }
    Ok(output)
}

fn build_mtr3(
    container: &mut Container,
    trains: &[TrainDefinition],
    namespace: &str,
    only_visible: bool,
    bbmodel_format: &str,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let mut custom = serde_json::Map::new();
    for train in trains {
        if bbmodel_format == "bbmodel" && train_uses_bbmodels(container, train, only_visible) { build_mtr3_bbmodel(container,train,namespace,only_visible,&mut custom,files)?; continue; }
        let mut segments = Vec::new();
        let mut property_parts = Vec::new();
        let mut door_max = 0;
        for carriage in &train.carriages {
            let (whitelist, blacklist) = carriage.placement.expressions()?;
            let base = export_base(&train.export_id, &carriage.export_id);
            let mut combined_parts = Vec::new();
            let mut combined_materials = Vec::new();
            let mut material_textures = Vec::new();
            let mut translucent_materials = BTreeSet::new();
            for (layers, z_offset) in [
                (&carriage.body_models, 0.0),
                (&carriage.bogie_1_models, carriage.bogie_1_position),
                (&carriage.bogie_2_models, carriage.bogie_2_position),
            ] {
                for layer in layers.iter().filter(|layer| !only_visible || layer.visible) {
                    let (asset, mut document) = load_asset(container, &layer.asset_id)?;
                    apply_layer_edits(&mut document, layer, only_visible)?;
                    name_parts(&mut document, &layer.id);
                    // NTE splits OBJ by material groups, including otherwise untextured geometry.
                    if document.parts.iter().any(|part| part.material.is_none()) {
                        let index = document.materials.len();
                        document.materials.push(ModelMaterial {
                            id: "__default".into(),
                            name: "Default".into(),
                            color: [1.0; 4],
                            texture: None,
                            properties: Default::default(),
                        });
                        for part in &mut document.parts {
                            if part.material.is_none() {
                                part.material = Some(index);
                            }
                        }
                    }
                    let offset = combined_materials.len();
                    for material in &document.materials {
                        material_textures.push(write_texture(
                            container,
                            &asset,
                            Some(material),
                            namespace,
                            &base,
                            layer,
                            files,
                        )?);
                    }
                    let flip_v = document.flip_v(layer.flip_texture_v);
                    combined_materials.extend(document.materials);
                    // NTE selects this batch by OBJ material name. A shared opaque material
                    // still needs its original name for parts outside the translucent batch.
                    let mut translucent_aliases = BTreeMap::new();
                    for part in &mut document.parts {
                        let stage = layer.render_stage_for(&part.id);
                        part.material = part.material.map(|index| {
                            let original = index + offset;
                            if stage != RenderStage::ExteriorTranslucent {
                                return original;
                            }
                            *translucent_aliases.entry(original).or_insert_with(|| {
                                let alias = combined_materials.len();
                                combined_materials.push(combined_materials[original].clone());
                                material_textures.push(material_textures[original].clone());
                                translucent_materials.insert(alias);
                                alias
                            })
                        });
                        translate_carriage_part(part, carriage.model_offset, z_offset)?;
                        if flip_v {
                            for uv in &mut part.texcoords {
                                uv[1] = 1.0 - uv[1];
                            }
                        }
                        // Qualified names replace inheritance rather than drawing an extra copy.
                        let (white, black) = layer
                            .part_rules
                            .get(&part.id)
                            .unwrap_or(&carriage.placement)
                            .expressions()?;
                        let door = layer.door_animations.get(&part.id).filter(|door| door.mtr3_enabled);
                        if let Some(door) = door { door_max = door_max.max(door.mtr3_travel()); }
                        property_parts.push(mtr3_part(
                            format!("{base}.obj/{}", part.name),
                            &white,
                            &black,
                            if stage == RenderStage::ExteriorTranslucent { RenderStage::Exterior } else { stage },
                            door,
                        )?);
                    }
                    combined_parts.extend(document.parts);
                }
            }
            let document = ModelDocument {
                parts: combined_parts,
                materials: combined_materials,
                warnings: Vec::new(),
                uv_origin_top_left: false,
            };
            files.insert(
                format!("assets/{namespace}/models/vehicle/{base}.obj"),
                write_obj_with_batches(&document, &format!("{base}.mtl"), &translucent_materials).into_bytes(),
            );
            files.insert(
                format!("assets/{namespace}/models/vehicle/{base}.mtl"),
                write_mtl_with_batches(&document, &material_textures, &translucent_materials).into_bytes(),
            );
            // Paired syntax is also used for one carriage. Preview instances never affect exports.
            segments.push(format!(
                "{namespace}:models/vehicle/{base}.obj|{whitelist};{blacklist};"
            ));
        }
        let properties_name = format!("{}_properties.json", train.export_id);
        files.insert(format!("assets/{namespace}/models/vehicle/{properties_name}"), pretty(&json!({"transport_mode":"train","length":train.carriages[0].length,"width":train.carriages[0].width,"door_max":door_max,"parts":property_parts}))?);
        custom.insert(train.export_id.clone(),json!({"name":train.name,"description":train.description,"color":train.color,"base_train_type":train.mtr3_base_train_type,"model":segments.join("|"),"model_properties":format!("{namespace}:models/vehicle/{properties_name}"),"texture_id":format!("{namespace}:textures/white.png"),"flipV":false}));
    }
    files.insert(
        format!("assets/{namespace}/textures/white.png"),
        solid_png([1.0; 4])?,
    );
    files.insert(
        format!("assets/{namespace}/mtr_custom_resources.json"),
        pretty(&json!({"custom_trains":custom}))?,
    );
    Ok(())
}

pub fn load_eye_candies(container: &mut Container) -> Result<Vec<EyeCandyDefinition>, String> {
    load_for_export(container)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StaticModelKind {
    Rail,
    EyeCandy,
}

impl StaticModelKind {
    fn label(self) -> &'static str {
        match self {
            Self::Rail => "Rail",
            Self::EyeCandy => "Eye candy",
        }
    }
}

fn validate_static_bindings(document: &ModelDocument, layer: &ModelLayer, validate_properties: bool) -> Result<(), String> {
    for binding in &layer.material_bindings {
        if validate_properties {
            binding.properties.validate()?;
        }
        if !document.materials.iter().any(|material| material.id == binding.material_id) {
            return Err(format!("Unknown material binding: {}", binding.material_id));
        }
    }
    Ok(())
}

fn validate_static_models(
    container: &mut Container,
    layers: &[ModelLayer],
    options: &ExportOptions,
    kind: StaticModelKind,
    mut report: impl FnMut(Option<&ModelLayer>, &str, String),
) {
    let label = kind.label();
    let mut geometry = false;
    for layer in layers.iter().filter(|layer| !options.only_visible || layer.visible) {
        let result = (|| -> Result<(), String> {
            let (asset, mut document) = load_asset(container, &layer.asset_id)?;
            if kind == StaticModelKind::EyeCandy {
                validate_static_bindings(&document, layer, true)?;
            }
            apply_layer_edits(&mut document, layer, options.only_visible)?;
            geometry |= !document.parts.is_empty();
            for part in &document.parts {
                if part.positions.is_empty() || part.indices.is_empty() || part.indices.len() % 3 != 0
                    || part.indices.iter().any(|i| *i as usize >= part.positions.len())
                    || (!part.normals.is_empty() && part.normals.len() != part.positions.len())
                    || (!part.texcoords.is_empty() && part.texcoords.len() != part.positions.len())
                    || part.positions.iter().flatten().chain(part.normals.iter().flatten()).chain(part.texcoords.iter().flatten()).any(|v| !v.is_finite()) {
                    return Err(format!("Part {} contains invalid mesh data.", part.name));
                }
                if part.material.is_some_and(|index| index >= document.materials.len()) {
                    return Err(format!("{label} part references a missing material."));
                }
            }
            if kind == StaticModelKind::Rail {
                validate_static_bindings(&document, layer, false)?;
            }
            for material in &document.materials {
                if material.color.iter().any(|value| !value.is_finite()) {
                    return Err(format!("{label} material has an invalid color."));
                }
                pbr_texture_bundle(container, &asset, Some(material), layer, false)?;
            }
            if !layer.part_rules.is_empty() {
                return Err(format!("Train placement rules cannot be applied to {} models.", label.to_ascii_lowercase()));
            }
            Ok(())
        })();
        if let Err(error) = result { report(Some(layer), "models", error); }
    }
    if !geometry {
        report(None, "models", format!("{label} has no exportable geometry. Import a model or make a layer visible."));
    }
}

fn validate_eye_candies(container: &mut Container, eye_candies: &[EyeCandyDefinition], options: &ExportOptions, issues: &mut Vec<ValidationIssue>) {
    let mut ids = BTreeSet::new();
    for eye_candy in eye_candies {
        let mut report = |layer: Option<&ModelLayer>, field: &str, message: String| {
            issues.push(ValidationIssue {severity: "error".into(), message, train_id: None, rail_id: None, sign_id: None, eye_candy_id: Some(eye_candy.id.clone()), carriage_id: None, layer_id: layer.map(|l| l.id.clone()), field: Some(field.into())});
        };
        if !valid_id(&eye_candy.export_id) || !ids.insert(eye_candy.export_id.clone()) {
            report(None, "exportId", "Eye candy export IDs must be valid and unique.".into());
        }
        if eye_candy.name.trim().is_empty() { report(None, "name", "Eye candy needs a display name.".into()); }
        if eye_candy.color.len() != 6 || !eye_candy.color.chars().all(|c| c.is_ascii_hexdigit()) { report(None, "color", "Eye candy color must contain six hexadecimal digits.".into()); }
        validate_static_models(container, &eye_candy.models, options, StaticModelKind::EyeCandy, report);
    }
}

fn validate_mtr4_part_kinds(
    layer: &ModelLayer, document: &ModelDocument, options: &ExportOptions,
    body: bool, native: bool, errors: &mut Vec<(String, String)>,
) {
    let mut kinds = Vec::new();
    for part in &document.parts {
        if options.only_visible && layer.hidden_parts.contains(&part.id) { continue; }
        if let Some(behavior) = layer.mtr4_parts.get(&part.id) {
            if !kinds.contains(&behavior.kind) { kinds.push(behavior.kind); }
        }
    }
    let mut report = |field: &str, message: &str| errors.push((field.into(), message.into()));
    for kind in kinds {
        match kind {
            PartKind::Floor | PartKind::Doorway | PartKind::WeatherCover if !body =>
                report("models.bodyRegion", "Add floor, doorway and weather-cover regions to a body model layer."),
            PartKind::Display if !native =>
                report("models.partBehavior", "Displays require native BBMODEL export."),
            PartKind::Floor if !native && !options.mtr4_mesh_regions =>
                report("models.meshFloor", "Mesh floors require a build with PR #1529 and the corresponding export option."),
            PartKind::Doorway if !native && !options.mtr4_mesh_regions =>
                report("models.meshDoorway", "Mesh doorways require a build with PR #1529 and the corresponding export option."),
            PartKind::WeatherCover if !options.mtr4_mesh_regions =>
                report("models.weatherCover", "Weather cover requires a build with PR #1529 and the corresponding export option."),
            _ => {}
        }
    }
}

fn valid_inter_car_model(container: &mut Container, model: &InterCarModel) -> bool {
    [model.width, model.height, model.z_offset].into_iter().all(|value| value.is_finite() && value >= 0.0)
        && model.y_offset.is_finite()
        && model.textures.iter().flatten().all(|hash| project_texture(container, hash).is_ok())
}

fn validate_signs(container: &mut Container, signs: &[SignDefinition], options: &ExportOptions, issues: &mut Vec<ValidationIssue>) {
    let mut ids = BTreeSet::new();
    for sign in signs {
        let mut report = |field: &str, message: &str| issues.push(ValidationIssue {
            severity: "error".into(), message: message.into(), sign_id: Some(sign.id.clone()),
            train_id: None, rail_id: None, eye_candy_id: None, carriage_id: None,
            layer_id: None, field: Some(field.into()),
        });
        if options.target != "mtr4" {
            report("target", "Custom signs require MTR 4 export.");
            continue;
        }
        if !valid_id(&sign.export_id) || !ids.insert(&sign.export_id) {
            report("exportId", "Sign export IDs must be valid and unique.");
        }
        if !sign.background_color.is_empty() && !is_rgb_hex(&sign.background_color) {
            report("backgroundColor", "Sign background color must contain six hexadecimal digits.");
        }
        if !sign.texture_hash.as_deref().is_some_and(|hash| project_texture(container, hash).is_ok()) {
            report("textureHash", "Choose a valid texture for the sign.");
        }
    }
}

fn is_rgb_hex(value: &str) -> bool {
    value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn project_texture(container: &mut Container, hash: &str) -> Result<Vec<u8>, String> {
    crate::normalize_png(&container.read_blob(hash)?)
}

fn export_project_texture(container: &mut Container, namespace: &str, directory: &str, hash: &str, files: &mut BTreeMap<String, Vec<u8>>) -> Result<String, String> {
    let bytes = project_texture(container, hash)?;
    let name = store_texture_bundle(files, &format!("assets/{namespace}/{directory}"), bytes, None)?;
    Ok(format!("{namespace}:{directory}/{name}"))
}

fn build_signs(container: &mut Container, files: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let signs = load_for_export::<SignDefinition>(container)?;
    if signs.is_empty() { return Ok(()); }
    let namespace = container.index.namespace.clone();
    let mut entries = Vec::new();
    for sign in signs {
        let texture = export_project_texture(container, &namespace, "textures/sign",
            sign.texture_hash.as_deref().ok_or("Missing sign texture")?, files)?;
        entries.push(json!({
            "id": format!("{namespace}:{}", sign.export_id), "textureResource": texture,
            "customText": sign.custom_text, "flipCustomText": sign.flip_custom_text,
            "flipTexture": sign.flip_texture, "small": sign.small, "backgroundColor": sign.background_color,
        }));
    }
    let mut manifest: Value = serde_json::from_slice(files.get(MTR4_MANIFEST).ok_or("Missing resource manifest")?)
        .map_err(|error| error.to_string())?;
    manifest["signs"] = json!(entries);
    files.insert(MTR4_MANIFEST.into(), pretty(&manifest)?);
    Ok(())
}

fn build_eye_candies(container: &mut Container, options: &ExportOptions, files: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let eye_candies = load_eye_candies(container)?;
    if eye_candies.is_empty() { return Ok(()); }
    let namespace = container.index.namespace.clone();
    let mut objects = Vec::new();
    let mut nte = serde_json::Map::new();
    for eye_candy in eye_candies {
        let base = format!("models/eye_candy/{}", eye_candy.export_id);
        let (format, textures) = write_static_model(container, &eye_candy.models, &namespace, &base, options, files)?;
        if options.target == "mtr4" {
            objects.push(json!({"id":format!("{namespace}:{}",eye_candy.export_id),"name":eye_candy.name,"color":eye_candy.color,"modelResource":format!("{namespace}:{base}.{format}"),"textureResource":format!("{namespace}:models/eye_candy/{}",textures.first().ok_or("Eye candy has no texture")?),"flipTextureV":false,"translation":{"x":0,"y":0,"z":0},"rotation":{"x":0,"y":0,"z":0},"scale":{"x":1,"y":1,"z":1},"mirror":{"x":false,"y":false,"z":false}}));
        } else {
            nte.insert(format!("{namespace}:{}",eye_candy.export_id),json!({"name":eye_candy.name,"model":format!("{namespace}:{base}.obj"),"flipV":false}));
        }
    }
    if options.target == "mtr4" {
        let path = MTR4_MANIFEST.to_string();
        let mut resources: Value = serde_json::from_slice(files.get(&path).ok_or("Missing resource manifest")?).map_err(|e|e.to_string())?;
        resources["objects"] = Value::Array(objects);
        files.insert(path, pretty(&resources)?);
    } else {
        files.insert(format!("assets/mtrsteamloco/eyecandies/{namespace}.json"), pretty(&Value::Object(nte))?);
    }
    Ok(())
}

pub fn load_rails(container: &mut Container) -> Result<Vec<RailDefinition>, String> {
    load_for_export(container)
}

fn validate_rails(container: &mut Container, rails: &[RailDefinition], options: &ExportOptions, issues: &mut Vec<ValidationIssue>) {
    let mut ids = BTreeSet::new();
    for rail in rails {
        let mut report = |layer: Option<&ModelLayer>, field: &str, message: String| {
            issues.push(ValidationIssue {severity: "error".into(), message, train_id: None, sign_id: None, rail_id: Some(rail.id.clone()), eye_candy_id: None, carriage_id: None, layer_id: layer.map(|l| l.id.clone()), field: Some(field.into())});
        };
        if !valid_id(&rail.export_id) || !ids.insert(rail.export_id.clone()) {
            report(None, "exportId", "Rail export IDs must be valid and unique.".into());
        }
        if !rail.repeat_interval.is_finite() || rail.repeat_interval <= 0.0 {
            report(None, "repeatInterval", "Rail repeat interval must be finite and greater than zero.".into());
        }
        validate_static_models(container, &rail.models, options, StaticModelKind::Rail, report);
    }
}

fn build_rails(container: &mut Container, options: &ExportOptions, files: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let rails = load_rails(container)?;
    if rails.is_empty() { return Ok(()); }
    let namespace = container.index.namespace.clone();
    let mut entries = Vec::new();
    let mut nte = serde_json::Map::new();
    for rail in rails {
        let base = format!("models/rail/{}", rail.export_id);
        let (format, textures) = write_static_model(container, &rail.models, &namespace, &base, options, files)?;
        if options.target == "mtr4" {
            entries.push(json!({"id":format!("{namespace}:{}",rail.export_id),"name":rail.name,"color":"777777","modelResource":format!("{namespace}:{base}.{format}"),"textureResource":format!("{namespace}:models/rail/{}",textures[0]),"flipTextureV":false,"repeatInterval":rail.repeat_interval,"modelYOffset":0}));
        } else {
            nte.insert(format!("{namespace}:{}",rail.export_id),json!({"name":rail.name,"model":format!("{namespace}:{base}.obj"),"repeatInterval":rail.repeat_interval,"yOffset":0,"flipV":false}));
        }
    }
    if options.target == "mtr4" {
        let path = MTR4_MANIFEST.to_string();
        let mut resources: Value = serde_json::from_slice(files.get(&path).ok_or("Missing resource manifest")?).map_err(|e|e.to_string())?;
        resources["rails"] = Value::Array(entries);
        files.insert(path, pretty(&resources)?);
    } else {
        // NTE scans this namespace specifically, regardless of model namespace.
        files.insert(format!("assets/mtrsteamloco/rails/{namespace}.json"), pretty(&Value::Object(nte))?);
    }
    Ok(())
}

// Static resources share texture, UV, visibility and transform semantics.
fn write_static_model(container: &mut Container, layers: &[ModelLayer], namespace: &str, base: &str, options: &ExportOptions, files: &mut BTreeMap<String, Vec<u8>>) -> Result<(String, Vec<String>), String> {
    let directory = base.rsplit_once('/').ok_or("Invalid static model path")?.0;
    let mut combined = ModelDocument { parts: vec![], materials: vec![], warnings: vec![], uv_origin_top_left: false };
    let mut textures = Vec::new();
    for layer in layers.iter().filter(|l| !options.only_visible || l.visible) {
        let (asset, mut doc) = load_asset(container, &layer.asset_id)?;
        apply_layer_edits(&mut doc, layer, options.only_visible)?;
        name_parts(&mut doc, &layer.id);
        if doc.parts.iter().any(|p| p.material.is_none()) {
            let index = doc.materials.len();
            doc.materials.push(ModelMaterial { id: "__default".into(), name: "Default".into(), color: [1.0;4], texture: None, properties: Default::default() });
            for part in &mut doc.parts { if part.material.is_none() { part.material = Some(index); } }
        }
        let offset = combined.materials.len();
        for material in &doc.materials {
            let (bytes,maps)=pbr_texture_bundle(container,&asset,Some(material),layer,false)?;
            textures.push(store_texture_bundle(files,&format!("assets/{namespace}/{directory}"),bytes,maps)?);
        }
        let flip = doc.flip_v(layer.flip_texture_v);
        for part in &mut doc.parts {
            part.material = part.material.map(|i| i + offset);
            if flip { for uv in &mut part.texcoords { uv[1] = 1.0 - uv[1]; } }
        }
        combined.parts.extend(doc.parts);
        combined.materials.extend(doc.materials);
    }
    let format = if options.target == "mtr4" && options.model_format == "mqo" { "mqo" } else { "obj" };
    let model = if format == "mqo" {
        let mut mqo = write_mqo(&combined);
        for texture in &textures { mqo = mqo.replacen("tex(\"default.png\")", &format!("tex(\"{texture}\")"), 1); }
        mqo
    } else {
        files.insert(format!("assets/{namespace}/{base}.mtl"), write_mtl(&combined, &textures).into_bytes());
        write_obj(&combined, &format!("{}.mtl", base.rsplit('/').next().unwrap()))
    };
    files.insert(format!("assets/{namespace}/{base}.{format}"), model.into_bytes());
    Ok((format.into(), textures))
}

fn export_base(train: &str, carriage: &str) -> String {
    let hash = blake3::hash(format!("{train}\0{carriage}").as_bytes()).to_hex();
    format!("{train}_{carriage}_{}", &hash[..12])
}

fn translate_carriage_part(
    part: &mut ModelPart,
    model_offset: [f32; 3],
    bogie_position: f32,
) -> Result<(), String> {
    let mut offset = crate::model_pose::carriage_translation(model_offset);
    offset[2] += bogie_position;
    if offset == [0.0; 3] {
        return Ok(());
    }
    for position in &mut part.positions {
        for (value, delta) in position.iter_mut().zip(offset) {
            *value += delta;
        }
        if position.iter().any(|value| !value.is_finite()) {
            return Err("Model offset exceeds supported coordinate range.".into());
        }
    }
    Ok(())
}

fn transform_part(part: &mut ModelPart, transform: &ModelTransform) -> Result<(), String> {
    let pose = crate::model_pose::ModelPose::new(transform, [0.0; 3])?;
    for position in &mut part.positions {
        let scaled = std::array::from_fn(|axis| position[axis] * pose.scale[axis]);
        let rotated = pose.rotate(scaled);
        *position = std::array::from_fn(|axis| rotated[axis] + pose.translation[axis]);
        if position.iter().any(|value| !value.is_finite()) {
            return Err("Model transform exceeds supported coordinate range.".into());
        }
    }
    // Inverse transpose of R*S is R*inverse(S). Positive scales preserve winding.
    for normal in &mut part.normals {
        let inverse_scaled = std::array::from_fn(|axis| normal[axis] / pose.scale[axis]);
        let rotated = pose.rotate(inverse_scaled);
        let length = rotated
            .iter()
            .map(|value| (*value as f64).powi(2))
            .sum::<f64>()
            .sqrt();
        if !length.is_finite() {
            return Err("Model transform exceeds supported normal range.".into());
        }
        *normal = if length > 0.0 {
            rotated.map(|value| (value as f64 / length) as f32)
        } else {
            [0.0; 3]
        };
    }
    Ok(())
}

fn apply_layer_edits(
    document: &mut ModelDocument,
    layer: &ModelLayer,
    only_visible: bool,
) -> Result<(), String> {
    for material in &mut document.materials {
        if let Some(binding) = layer
            .material_bindings
            .iter()
            .find(|b| b.material_id == material.id)
        {
            binding.properties.validate()?;
            material.properties.overlay(&binding.properties);
            if let Some(opacity) = binding.properties.opacity {
                material.color[3] = opacity;
            }
        }
    }
    document
        .parts
        .retain(|part| !only_visible || !layer.hidden_parts.contains(&part.id));
    for part in &mut document.parts {
        if let Some(transform) = layer.part_transforms.get(&part.id) {
            transform_part(part, transform)?;
        }
        transform_part(part, &layer.transform)?;
    }
    // Remove unused materials so hidden parts do not require unavailable textures.
    let used: BTreeSet<usize> = document
        .parts
        .iter()
        .filter_map(|part| part.material)
        .collect();
    let mut indices = BTreeMap::new();
    let mut materials = Vec::new();
    for (index, material) in document.materials.iter().enumerate() {
        if used.contains(&index) {
            indices.insert(index, materials.len());
            materials.push(material.clone());
        }
    }
    for part in &mut document.parts {
        if let Some(index) = part.material {
            part.material = Some(
                *indices
                    .get(&index)
                    .ok_or_else(|| "Part references a missing material.".to_string())?,
            );
        }
    }
    document.materials = materials;
    Ok(())
}

fn name_parts(document: &mut ModelDocument, layer_id: &str) {
    for (index, part) in document.parts.iter_mut().enumerate() {
        let hash = blake3::hash(format!("{layer_id}\0{}\0{index}", part.id).as_bytes()).to_hex();
        part.name = format!("{}_{}", safe_name(&part.name), &hash[..12]);
    }
}

fn material_groups(document: &ModelDocument) -> Vec<(Option<usize>, Vec<ModelPart>)> {
    let mut map: BTreeMap<Option<usize>, Vec<ModelPart>> = BTreeMap::new();
    for part in &document.parts {
        map.entry(part.material).or_default().push(part.clone());
    }
    map.into_iter().collect()
}
fn write_mtr4_properties(
    container: &mut Container, document: &ModelDocument, layer: &ModelLayer,
    namespace: &str, suffix: &str, include_inter_car_models: bool, files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let mut properties = mtr4_properties(document, layer);
    let mut definitions = vec![json!({"name":"origin","positions":[{"x":0,"y":0,"z":0}],"positionsFlipped":[]})];
    for (index, part) in document.parts.iter().enumerate() {
        let Some(behavior) = layer.mtr4_parts.get(&part.id) else { continue };
        if behavior.positions.is_empty() && behavior.flipped_positions.is_empty() { continue; }
        let name = format!("part_{index}");
        let coordinates = |positions: &[[f64; 3]]| positions.iter()
            .map(|[x,y,z]| json!({"x":x,"y":y,"z":z})).collect::<Vec<_>>();
        definitions.push(json!({"name":name, "positions":coordinates(&behavior.positions),
            "positionsFlipped":coordinates(&behavior.flipped_positions)}));
        properties["parts"][index]["positionDefinitions"] = json!([name]);
    }
    if include_inter_car_models {
        for (prefix, model) in [("gangway", &layer.gangway), ("barrier", &layer.barrier)] {
            let Some(model) = model else { continue };
            for (field, value) in [("Width",model.width), ("Height",model.height),
                ("YOffset",model.y_offset), ("ZOffset",model.z_offset)] {
                properties[format!("{prefix}{field}")] = json!(value);
            }
            for (face, texture) in ["InnerSide","InnerTop","InnerBottom","OuterSide","OuterTop","OuterBottom"].into_iter().zip(&model.textures) {
                if let Some(hash) = texture {
                    let resource = export_project_texture(container, namespace, "textures/inter_car", hash, files)?;
                    properties[format!("{prefix}{face}Resource")] = json!(resource);
                }
            }
        }
    }
    files.insert(format!("assets/{namespace}/properties/vehicle/{suffix}.json"), pretty(&properties)?);
    files.insert(format!("assets/{namespace}/properties/definition/{suffix}.json"),
        pretty(&json!({"positionDefinitions": definitions}))?);
    Ok(())
}

fn mtr4_properties(document: &ModelDocument, layer: &ModelLayer) -> Value {
    let parts: Vec<_> = document.parts.iter().map(|part| {
        let door = layer.door_animations.get(&part.id);
        let [x, z] = door.map_or([0.0; 2], |door| door.mtr4_multipliers());
        let behavior = layer.mtr4_parts.get(&part.id).cloned().unwrap_or_default();
        json!({
            "names": [safe_name(&part.name)], "positionDefinitions": ["origin"],
            "condition": behavior.condition, "renderStage": layer.render_stage_for(&part.id).mtr4(), "type": behavior.kind,
            "displayXPadding": behavior.display_x_padding, "displayYPadding": behavior.display_y_padding,
            "displayColorCjk": behavior.display_color_cjk.as_deref().unwrap_or("FFFFFF"),
            "displayColor": behavior.display_color.as_deref().unwrap_or("FFFFFF"),
            "displayMaxLineHeight": behavior.display_max_line_height.unwrap_or(1.5),
            "displayCjkSizeRatio": behavior.display_cjk_size_ratio.unwrap_or(1.0),
            "displayPadZeros": behavior.display_pad_zeros, "displayOptions": behavior.display_options,
            "displayType": behavior.display_type, "displayDefaultText": behavior.display_text,
            "doorXMultiplier": x, "doorZMultiplier": z,
            "doorAnimationType": door.map_or("STANDARD", |door| door.preset.mtr4()),
            "renderFromOpeningDoorTime": behavior.opening_from, "renderUntilOpeningDoorTime": behavior.opening_until,
            "renderFromClosingDoorTime": behavior.closing_from, "renderUntilClosingDoorTime": behavior.closing_until,
            "flashOffTime": behavior.flash_off, "flashOnTime": behavior.flash_on,
        })
    }).collect();
    json!({"parts":parts,"modelYOffset":0,"gangwayInnerSideResource":"","gangwayInnerTopResource":"","gangwayInnerBottomResource":"","gangwayOuterSideResource":"","gangwayOuterTopResource":"","gangwayOuterBottomResource":"","gangwayWidth":0,"gangwayHeight":0,"gangwayYOffset":0,"gangwayZOffset":0,"barrierInnerSideResource":"","barrierInnerTopResource":"","barrierInnerBottomResource":"","barrierOuterSideResource":"","barrierOuterTopResource":"","barrierOuterBottomResource":"","barrierWidth":0,"barrierHeight":0,"barrierYOffset":0,"barrierZOffset":0})
}
fn mtr3_part(name: String, whitelist: &str, blacklist: &str, stage: RenderStage, door: Option<&DoorAnimation>) -> Result<Value, String> {
    let stage = stage.mtr3().ok_or(NTE_EXTERIOR_TRANSLUCENCY_REQUIRES_OBJ)?;
    let offset = door.map_or("none", |door| door.mtr3_offset());
    Ok(json!({"name":name,"stage":stage,"mirror":false,"skip_rendering_if_too_far":false,"door_offset":offset,"render_condition":"all","positions":[[0,0]],"whitelisted_cars":whitelist,"blacklisted_cars":blacklist}))
}

fn write_obj(document: &ModelDocument, mtl: &str) -> String {
    write_obj_with_batches(document, mtl, &BTreeSet::new())
}

fn obj_material_name(index: usize, translucent_materials: &BTreeSet<usize>) -> String {
    let batch = if translucent_materials.contains(&index) { "#exteriortranslucent" } else { "" };
    format!("material_{index}{batch}")
}

fn write_obj_with_batches(document: &ModelDocument, mtl: &str, translucent_materials: &BTreeSet<usize>) -> String {
    let mut out = format!("# Exported by MTR Pack Studio\nmtllib {mtl}\n");
    let (mut vertex_offset, mut uv_offset, mut normal_offset) = (1u32, 1u32, 1u32);
    for part in &document.parts {
        out += &format!("o {}\ng {}\n", safe_name(&part.name), safe_name(&part.name));
        if let Some(index) = part.material {
            out += &format!("usemtl {}\n", obj_material_name(index, translucent_materials));
        }
        for p in &part.positions {
            out += &format!("v {} {} {}\n", -p[0], p[1], p[2]);
        }
        for uv in &part.texcoords {
            out += &format!("vt {} {}\n", uv[0], uv[1]);
        }
        for n in &part.normals {
            out += &format!("vn {} {} {}\n", -n[0], n[1], n[2]);
        }
        let has_uv = part.texcoords.len() == part.positions.len();
        let has_normal = part.normals.len() == part.positions.len();
        for tri in part.indices.chunks_exact(3) {
            out.push('f');
            for index in [tri[0], tri[2], tri[1]] {
                out += &format!(" {}", vertex_offset + index);
                if has_uv || has_normal {
                    out.push('/');
                    if has_uv {
                        out += &(uv_offset + index).to_string();
                    }
                }
                if has_normal {
                    out += &format!("/{}", normal_offset + index);
                }
            }
            out.push('\n');
        }
        vertex_offset += part.positions.len() as u32;
        uv_offset += part.texcoords.len() as u32;
        normal_offset += part.normals.len() as u32;
    }
    out
}

fn write_mtl(document: &ModelDocument, textures: &[String]) -> String {
    write_mtl_with_batches(document, textures, &BTreeSet::new())
}

fn write_mtl_with_batches(document: &ModelDocument, textures: &[String], translucent_materials: &BTreeSet<usize>) -> String {
    let mut out = String::from("# Exported by MTR Pack Studio\n");
    for index in 0..document.materials.len() {
        out += &format!(
            "newmtl {}\nKd 1 1 1\nd 1\nmap_Kd {}\n\n",
            obj_material_name(index, translucent_materials),
            textures[index]
        );
    }
    out
}
fn write_mtl_single(document: &ModelDocument, texture: &str) -> String {
    let mut out = String::from("# Exported by MTR Pack Studio\n");
    for index in 0..document.materials.len() {
        out += &format!(
            "newmtl material_{index}\nKd {} {} {}\nd {}\nmap_Kd {texture}\n\n",
            1.0, 1.0, 1.0, 1.0
        );
    }
    out
}
fn write_mqo(document: &ModelDocument) -> String {
    let mut out = String::from("Metasequoia Document\nFormat Text Ver 1.0\n\n");
    out += &format!("Material {} {{\n", document.materials.len());
    for material in &document.materials {
        out += &format!(
            " \"{}\" col(1 1 1 1) dif(1) tex(\"default.png\")\n",
            safe_name(&material.name)
        );
    }
    out += "}\n";
    for part in &document.parts {
        out += &format!(
            "Object \"{}\" {{\n vertex {} {{\n",
            safe_name(&part.name),
            part.positions.len()
        );
        // MTR 4.0.5 MQO conversion uses centimetres, and reverses each face.
        for p in &part.positions {
            out += &format!("  {} {} {}\n", -p[0] * 100.0, p[1] * 100.0, p[2] * 100.0);
        }
        out += " }\n";
        out += &format!(" face {} {{\n", part.indices.len() / 3);
        for tri in part.indices.chunks_exact(3) {
            out += &format!("  3 V({} {} {})", tri[0], tri[1], tri[2]);
            if let Some(m) = part.material {
                out += &format!(" M({m})");
            }
            if part.texcoords.len() == part.positions.len() {
                out += " UV(";
                for (i, index) in tri.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    let uv = part.texcoords[*index as usize];
                    out += &format!("{} {}", uv[0], uv[1]);
                }
                out.push(')');
            }
            out.push('\n');
        }
        out += " }\n}\n";
    }
    out += "Eof\n";
    out
}

fn texture_bytes(
    container: &mut Container,
    asset: &AssetDefinition,
    material: Option<&ModelMaterial>,
    layer: &ModelLayer,
    lab_pbr: bool,
) -> Result<Vec<u8>, String> {
    let color = material.map(|value| value.color).unwrap_or([1.0; 4]);
    let binding = material
        .and_then(|m| {
            layer
                .material_bindings
                .iter()
                .find(|b| b.material_id == m.id)
        })
        .and_then(|b| b.texture_asset_id.as_ref());
    let data = if let Some(hash) = binding {
        Some(
            container
                .read_blob(hash)
                .map_err(|e| format!("Replacement texture is missing: {e}"))?,
        )
    } else if let Some(texture) = material.and_then(|m| m.texture.as_ref()) {
        let normalized = texture.replace('\\', "/");
        let name = normalized.rsplit('/').next().unwrap_or(&normalized);
        let exact = asset.dependencies.iter().find(|dep| {
            dep.name
                .replace('\\', "/")
                .eq_ignore_ascii_case(&normalized)
        });
        let matches: Vec<_> = asset
            .dependencies
            .iter()
            .filter(|dep| {
                dep.name
                    .replace('\\', "/")
                    .rsplit('/')
                    .next()
                    .is_some_and(|v| v.eq_ignore_ascii_case(name))
            })
            .collect();
        let dependency = exact
            .or_else(|| {
                if matches.len() == 1 {
                    Some(matches[0])
                } else {
                    None
                }
            })
            .ok_or_else(|| {
                format!("Texture {texture} is missing or ambiguous; assign a replacement texture.")
            })?;
        Some(container.read_blob(&dependency.hash)?)
    } else {
        None
    };
    if let Some(bytes) = data {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16384);
        limits.max_image_height = Some(16384);
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        let mut image = reader
            .decode()
            .map_err(|e| format!("Cannot decode texture: {e}"))?
            .to_rgba8();
        for pixel in image.pixels_mut() {
            for (channel, factor) in color.into_iter().enumerate() {
                let factor = factor.clamp(0.0, 1.0);
                pixel[channel] = if lab_pbr && channel < 3 {
                    crate::lab_pbr::encode_scaled_color(pixel[channel], factor)
                } else {
                    (pixel[channel] as f32 * factor).round() as u8
                };
            }
        }
        let mut output = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut output, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(output.into_inner())
    } else {
        if lab_pbr {
            let [r, g, b, a] = color.map(|v| v.clamp(0.0, 1.0));
            let [r, g, b] = [r, g, b].map(|v| crate::lab_pbr::encode_scaled_color(255, v));
            crate::lab_pbr::png(&image::RgbaImage::from_pixel(1, 1, image::Rgba([r, g, b, (a * 255.0).round() as u8])))
        } else {
            solid_png(color)
        }
    }
}
fn write_texture(
    container: &mut Container,
    asset: &AssetDefinition,
    material: Option<&ModelMaterial>,
    namespace: &str,
    _suffix: &str,
    layer: &ModelLayer,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<String, String> {
    let (bytes, maps) = pbr_texture_bundle(container, asset, material, layer, false)?;
    let path=store_texture_bundle(files,&format!("assets/{namespace}/textures/vehicle"),bytes,maps)?;
    Ok(format!("{namespace}:textures/vehicle/{path}"))
}

/// Resolve overrides as blob hashes and source channels as dependency filenames.
fn pbr_texture_bundle(container:&mut Container,asset:&AssetDefinition,material:Option<&ModelMaterial>,layer:&ModelLayer,flip:bool)->Result<(Vec<u8>,Option<[Vec<u8>;2]>),String> {
    let mut properties=material.map(|m|m.properties.clone()).unwrap_or_default();
    let binding=material.and_then(|m|layer.material_bindings.iter().find(|b|b.material_id==m.id));
    if let Some(b)=binding {properties.overlay(&b.properties);}
    let mut base=crate::lab_pbr::decode(&texture_bytes(container,asset,material,layer,crate::lab_pbr::has_pbr(&properties))?)?;
    let mut maps=BTreeMap::new();
    for (channel,name) in &properties.maps {
        let hash=if let Some(hash)=binding.and_then(|b|b.properties.maps.get(channel)){hash.clone()}else {
            let normalized=name.replace('\\',"/");let filename=normalized.rsplit('/').next().unwrap_or(name);
            let exact=asset.dependencies.iter().find(|d|d.name.replace('\\',"/").eq_ignore_ascii_case(&normalized));
            let matches:Vec<_>=asset.dependencies.iter().filter(|d|d.name.rsplit(['/', '\\']).next().is_some_and(|n|n.eq_ignore_ascii_case(filename))).collect();
            exact.or_else(||if matches.len()==1 {Some(matches[0])}else{None}).ok_or_else(||format!("PBR texture {name} is missing or ambiguous."))?.hash.clone()
        };
        maps.insert(*channel,container.read_blob(&hash)?);
    }
    // A solid base color inherits the detail map resolution. Every sibling has identical dimensions.
    let mut size=(base.width(),base.height());
    for bytes in maps.values(){let i=crate::lab_pbr::decode(bytes)?;size.0=size.0.max(i.width());size.1=size.1.max(i.height());}
    if size.0 as u64*size.1 as u64*4>256*1024*1024 {return Err("PBR texture dimensions exceed the image memory limit.".into());}
    base=image::imageops::resize(&base,size.0,size.1,image::imageops::FilterType::Nearest);
    let mut lab=crate::lab_pbr::encode(&properties,&maps,size)?;
    if flip && layer.flip_texture_v {
        base=image::imageops::flip_vertical(&base);
        if let Some([normal, specular]) = lab.as_mut() {
            let mut flipped_normal = image::imageops::flip_vertical(&crate::lab_pbr::decode(normal)?);
            // Native BBMODEL keeps its UVs, so the packed normals must reflect the tangent Y.
            for pixel in flipped_normal.pixels_mut() { pixel[1] = 255 - pixel[1]; }
            *normal = crate::lab_pbr::png(&flipped_normal)?;
            *specular = crate::lab_pbr::png(&image::imageops::flip_vertical(&crate::lab_pbr::decode(specular)?))?;
        }
    }
    Ok((crate::lab_pbr::png(&base)?,lab))
}

fn store_texture_bundle(files:&mut BTreeMap<String,Vec<u8>>,directory:&str,base:Vec<u8>,lab:Option<[Vec<u8>;2]>)->Result<String,String> {
    let mut hash=blake3::Hasher::new();hash.update(&base);
    if let Some(maps)=&lab {for bytes in maps {hash.update(&(bytes.len() as u64).to_le_bytes());hash.update(bytes);}}
    let stem=hash.finalize().to_hex().to_string();
    files.insert(format!("{directory}/{stem}.png"),base);
    if let Some([normal,spec])=lab {
        files.insert(format!("{directory}/{stem}_n.png"),normal);
        files.insert(format!("{directory}/{stem}_s.png"),spec);
        files.insert("texture.properties".into(),b"format=lab-pbr/1.3\n".to_vec());
    }
    Ok(format!("{stem}.png"))
}

fn solid_png(color: [f32; 4]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        let pixel = color.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8);
        writer.write_image_data(&pixel).map_err(|e| e.to_string())?;
    }
    Ok(bytes)
}
fn write_zip(path: &Path, files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    for name in files.keys() {
        if name.contains('\\')
            || name.starts_with('/')
            || name
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
            || name.contains(':')
        {
            return Err(format!("Unsafe archive path: {name}"));
        }
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temporary = parent.join(format!(".mtr-export-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let file = File::create(&temporary).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o644);
        for (name, bytes) in files {
            zip.start_file(name, options).map_err(|e| e.to_string())?;
            zip.write_all(bytes).map_err(|e| e.to_string())?;
        }
        let file = zip.finish().map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        crate::container::atomic_replace(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn issue(
    issues: &mut Vec<ValidationIssue>,
    severity: &str,
    message: &str,
    train_id: Option<&str>,
    carriage_id: Option<&str>,
    field: Option<&str>,
) {
    issues.push(ValidationIssue {
        severity: severity.into(),
        message: message.into(),
        train_id: train_id.map(Into::into),
        rail_id: None, sign_id: None,
                        eye_candy_id: None,
        carriage_id: carriage_id.map(Into::into),
        layer_id: None,
        field: field.map(Into::into),
    })
}
fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value.len() <= 128
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.'))
}
fn safe_name(value: &str) -> String {
    let value: String = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if value.is_empty() {
        "part".into()
    } else {
        value
    }
}
fn pack_format(target: &str, version: &str) -> Option<u32> {
    match (target, version) {
        ("mtr4", "1.20.4") => Some(22),
        ("mtr3_nte", "1.16.5") => Some(6),
        ("mtr3_nte", "1.17.1") => Some(7),
        ("mtr3_nte", "1.18.2") => Some(8),
        ("mtr3_nte", "1.19.2") => Some(9),
        ("mtr3_nte", "1.19.3") => Some(12),
        ("mtr3_nte", "1.19.4") => Some(13),
        ("mtr3_nte", "1.20.1") => Some(15),
        _ => None,
    }
}
fn pretty(value: &Value) -> Result<Vec<u8>, String> {
    serde_json::to_vec_pretty(value).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mtr4_exports_one_vehicle_for_a_shared_carriage() {
        let root = std::env::temp_dir().join(format!("mtr-shared-export-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let mut container = Container::create(&root.join("export.mtrpack"), "Shared").unwrap();
        let mut first = TrainDefinition::new("First", "first");
        let mut second = TrainDefinition::new("Second", "second");
        let identity = first.carriages[0].id.clone();
        first.carriages[0].shared_id = Some(identity.clone());
        second.carriages[0].shared_id = Some(identity);
        let mut files = BTreeMap::new();
        build_mtr4(&mut container, &[first, second.clone()], "test", "obj", "obj", false, &mut files).unwrap();
        let manifest = MTR4_MANIFEST;
        let combined: Value = serde_json::from_slice(&files[manifest]).unwrap();
        let vehicles = combined["vehicles"].as_array().unwrap();
        assert_eq!(vehicles.len(), 1);
        assert!(vehicles[0]["tags"].as_array().unwrap().contains(&json!("family:second")));
        assert!(vehicles[0]["tags"].as_array().unwrap().contains(&json!("family:first")));
        build_mtr4(&mut container, &[second], "test", "obj", "obj", false, &mut files).unwrap();
        let remaining: Value = serde_json::from_slice(&files[manifest]).unwrap();
        assert_eq!(remaining["vehicles"][0]["id"], vehicles[0]["id"]);
        drop(container);
        std::fs::remove_dir_all(root).unwrap();
    }
    use crate::{
        container::ContentEntry,
        domain::{ModelFormat, ModelLayer, TrainDefinition},
    };
    use std::io::Read;
    fn document() -> ModelDocument {
        ModelDocument {
            parts: vec![ModelPart {
                id: "p".into(),
                name: "body shell".into(),
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![],
                texcoords: vec![],
                indices: vec![0, 1, 2],
                material: None,
            }],
            materials: vec![],
            warnings: vec![],
            uv_origin_top_left: false,
        }
    }
    fn rail_fixture(fixture: &mut Fixture) -> RailDefinition {
        let mut rail = RailDefinition::new("Test rail", "test_rail");
        rail.models = fixture.train.carriages[0].body_models.clone();
        rail.models[0].part_rules.clear();
        save_rail(fixture, &rail);
        rail
    }
    fn save_rail(fixture: &mut Fixture, rail: &RailDefinition) {
        let hash = fixture.container.put_blob(&serde_json::to_vec(rail).unwrap(), "application/json").unwrap();
        fixture.container.index.content = vec![ContentEntry { id: rail.id.clone(), kind: "rail".into(), name: rail.name.clone(), file: "rail.json".into(), updated_at: 0, resources: vec![hash] }];
        fixture.container.commit().unwrap();
    }
    fn save_eye_candy(fixture: &mut Fixture, value: &EyeCandyDefinition) {
        let hash = fixture.container.put_blob(&serde_json::to_vec(value).unwrap(), "application/json").unwrap();
        fixture.container.index.content = vec![ContentEntry { id:value.id.clone(), kind:"eye_candy".into(), name:value.name.clone(), file:"eye_candy.json".into(), updated_at:0, resources:vec![hash] }];
        fixture.container.commit().unwrap();
    }
    #[test]
    fn eye_candy_exports_alone_with_multiple_layers_textures_and_transforms() {
        let mut fixture = Fixture::new();
        let mut value = EyeCandyDefinition::new("Station bench", "bench");
        value.models = fixture.train.carriages[0].body_models.clone();
        value.models[0].part_rules.clear();
        value.models[0].transform.translation = [2.0, 3.0, 4.0];
        let mut second = value.models[0].clone(); second.id = "second".into(); second.transform.translation[1] = 6.0; value.models.push(second);
        save_eye_candy(&mut fixture, &value);
        for opt in [options("mtr4", "obj"), options("mtr4", "mqo"), options("mtr3_nte", "obj")] {
            assert!(validate(&mut fixture.container, &opt).unwrap().is_empty());
            let output = fixture.root.join("eye-candy.zip");
            export(&mut fixture.container, &output, &opt).unwrap();
            let bytes = fs::read(&output).unwrap(); export(&mut fixture.container, &output, &opt).unwrap(); assert_eq!(bytes,fs::read(&output).unwrap());
            let files = unzip(&output); let ns = &fixture.container.index.namespace;
            assert_eq!(files.keys().filter(|p|p.contains("models/eye_candy/") && p.ends_with(".png")).count(),2);
            let path = format!("assets/{ns}/models/eye_candy/bench.{}",opt.model_format);
            let source = std::str::from_utf8(&files[&path]).unwrap(); assert!(!source.contains("default.png"));
            if opt.target == "mtr4" {
                let manifest = read_json(&files, MTR4_MANIFEST);
                check_schema(&manifest, "customResources.json"); check_schema(&manifest["objects"][0], "objectResource.json");
                assert_eq!(manifest["objects"][0]["modelResource"],format!("{ns}:models/eye_candy/bench.{}",opt.model_format));
                assert_eq!(manifest["vehicles"],json!([])); assert_eq!(manifest["objects"][0]["scale"],json!({"x":1,"y":1,"z":1}));
            } else {
                let manifest = read_json(&files,&format!("assets/mtrsteamloco/eyecandies/{ns}.json"));
                assert_eq!(manifest[format!("{ns}:bench")]["model"],format!("{ns}:models/eye_candy/bench.obj"));
            }
            if opt.model_format == "obj" {
                assert!(source.contains("v -2 3 4")); assert!(source.contains("v -2 6 4"));
                assert_eq!(source.lines().filter(|line|line.starts_with("f ")).count(),4);
            }
        }
        fixture.finish();
    }
    #[test]
    fn eye_candy_visibility_validation_and_failed_exports_preserve_destination() {
        let mut fixture = Fixture::new(); let mut value = EyeCandyDefinition::new("Bench", "bench");
        value.models = fixture.train.carriages[0].body_models.clone(); value.models[0].part_rules.clear();
        value.models[0].hidden_parts.push("p2".into());
        let mut hidden = value.models[0].clone(); hidden.id="hidden".into(); hidden.visible=false; hidden.asset_id="missing".into(); value.models.push(hidden);
        save_eye_candy(&mut fixture,&value);
        for opt in [options("mtr4","obj"),options("mtr4","mqo"),options("mtr3_nte","obj")] {
            let visible = ExportOptions {only_visible:true,..opt}; let output = fixture.root.join("visible-eye.zip");
            export(&mut fixture.container,&output,&visible).unwrap();
            let before = fs::read(&output).unwrap();
            let issues=validate(&mut fixture.container,&ExportOptions {only_visible:false,..visible.clone()}).unwrap();
            assert!(issues.iter().any(|i|i.eye_candy_id.as_deref()==Some(&value.id)&&i.layer_id.as_deref()==Some("hidden")));
            assert!(export(&mut fixture.container,&output,&ExportOptions {only_visible:false,..visible.clone()}).is_err()); assert_eq!(before,fs::read(&output).unwrap());
            if visible.model_format=="obj" { let files=unzip(&output); let model=std::str::from_utf8(&files[&format!("assets/{}/models/eye_candy/bench.obj",fixture.container.index.namespace)]).unwrap(); assert_eq!(model.lines().filter(|l|l.starts_with("f ")).count(),1); }
        }
        value.export_id="../unsafe".into();value.color="oops".into();save_eye_candy(&mut fixture,&value);
        let issues=validate(&mut fixture.container,&options("mtr4","obj")).unwrap();assert!(issues.iter().any(|i|i.field.as_deref()==Some("exportId")));assert!(issues.iter().any(|i|i.field.as_deref()==Some("color")));
        fixture.finish();
    }
    #[test]
    fn rails_export_alone_in_both_targets_with_multiple_textures() {
        let mut fixture = Fixture::new();
        let rail = rail_fixture(&mut fixture);
        for opt in [options("mtr4", "obj"), options("mtr4", "mqo"), options("mtr3_nte", "obj")] {
            let output = fixture.root.join("rail.zip");
            assert!(validate(&mut fixture.container, &opt).unwrap().is_empty());
            export(&mut fixture.container, &output, &opt).unwrap();
            let bytes = fs::read(&output).unwrap();
            export(&mut fixture.container, &output, &opt).unwrap();
            assert_eq!(bytes, fs::read(&output).unwrap());
            let files = unzip(&output);
            let ns = &fixture.container.index.namespace;
            assert_eq!(files.keys().filter(|p|p.contains("models/rail/") && p.ends_with(".png")).count(), 2);
            let model = std::str::from_utf8(&files[&format!("assets/{ns}/models/rail/test_rail.{}", opt.model_format)]).unwrap();
            assert!(!model.contains("default.png"));
            if opt.target == "mtr4" {
                let manifest: Value = serde_json::from_slice(&files[MTR4_MANIFEST]).unwrap();
                check_schema(&manifest["rails"][0], "railResource.json");
                assert_eq!(manifest["rails"][0]["name"], rail.name);
                assert_eq!(manifest["rails"][0]["repeatInterval"], json!(rail.repeat_interval));
                assert_eq!(manifest["rails"][0]["flipTextureV"], false);
                assert_eq!(manifest["vehicles"], json!([]));
            } else {
                let manifest: Value = serde_json::from_slice(&files[&format!("assets/mtrsteamloco/rails/{ns}.json")]).unwrap();
                assert_eq!(manifest[format!("{ns}:test_rail")]["model"], format!("{ns}:models/rail/test_rail.obj"));
            }
        }
        fixture.finish();
    }
    #[test]
    fn rail_only_visible_omits_hidden_parts_and_layers() {
        let mut fixture = Fixture::new();
        let mut rail = rail_fixture(&mut fixture);
        rail.models[0].hidden_parts.push("p2".into());
        let mut hidden = rail.models[0].clone();
        hidden.id = "hidden".into();
        hidden.visible = false;
        hidden.asset_id = "missing-hidden".into();
        rail.models.push(hidden);
        save_rail(&mut fixture, &rail);
        for opt in [options("mtr4", "obj"), options("mtr3_nte", "obj")] {
            let opt = ExportOptions { only_visible: true, ..opt };
            let output = fixture.root.join("rail-visible.zip");
            export(&mut fixture.container, &output, &opt).unwrap();
            let files = unzip(&output);
            let model = std::str::from_utf8(&files[&format!("assets/{}/models/rail/test_rail.obj",fixture.container.index.namespace)]).unwrap();
            assert_eq!(model.lines().filter(|l|l.starts_with("f ")).count(), 1);
        }
        rail.export_id = "../escape".into();
        save_rail(&mut fixture, &rail);
        assert!(validate(&mut fixture.container, &options("mtr4", "obj")).unwrap().iter().any(|i| i.field.as_deref() == Some("exportId")));
        fixture.finish();
    }
    #[test]
    fn rail_validation_reports_context_and_visibility() {
        let mut fixture = Fixture::new();
        let mut rail = rail_fixture(&mut fixture);
        rail.repeat_interval = 0.0;
        save_rail(&mut fixture, &rail);
        let issues = validate(&mut fixture.container, &options("mtr4", "obj")).unwrap();
        assert!(issues.iter().any(|i| i.rail_id.as_deref() == Some(&rail.id) && i.field.as_deref() == Some("repeatInterval")));
        rail.repeat_interval = 0.6;
        rail.models[0].visible = false;
        save_rail(&mut fixture, &rail);
        assert!(validate(&mut fixture.container, &options("mtr4", "obj")).unwrap().is_empty());
        let opt = ExportOptions { only_visible: true, ..options("mtr4", "obj") };
        assert!(!validate(&mut fixture.container, &opt).unwrap().is_empty());
        rail.models[0].visible = true;
        rail.models[0].asset_id = "missing".into();
        save_rail(&mut fixture, &rail);
        assert!(validate(&mut fixture.container, &opt).unwrap().iter().any(|i|i.layer_id.as_deref() == Some(&rail.models[0].id)));
        fixture.finish();
    }
    #[test]
    fn render_stages_export_per_part_with_target_names() {
        let mut document = document();
        document.parts.push(ModelPart { id: "window".into(), name: "window".into(), ..document.parts[0].clone() });
        let mut layer: ModelLayer = serde_json::from_value(json!({"id":"layer","name":"Body","assetId":"asset"})).unwrap();
        layer.render_stage = crate::domain::RenderStage::Interior;
        layer.part_render_stages.insert("window".into(), crate::domain::RenderStage::InteriorTranslucent);
        let parts = mtr4_properties(&document, &layer)["parts"].as_array().unwrap().clone();
        assert_eq!(parts[0]["renderStage"], "INTERIOR");
        assert_eq!(parts[1]["renderStage"], "INTERIOR_TRANSLUCENT");
        assert_eq!(mtr3_part("window".into(), "", "", layer.render_stage_for("window"), None).unwrap()["stage"], "interior_translucent");
        assert_eq!(RenderStage::Light.mtr3(), Some("lights"));
        assert_eq!(RenderStage::AlwaysOnLight.mtr3(), Some("always_on_lights"));
    }
    #[test]
    fn saved_door_animations_export_after_reopening_the_project() {
        use crate::domain::{DoorPreset, DoorSide};
        let mut fixture = Fixture::new();
        let doors = BTreeMap::from([
            ("p".into(), DoorAnimation {
                side: DoorSide::Left,
                preset: DoorPreset::PlugSlow,
                outward: 0.125,
                longitudinal: 0.75,
                mtr3_enabled: true,
            }),
            ("p2".into(), serde_json::from_value::<DoorAnimation>(json!({
                "side": "right", "preset": "standard", "outward": 0.125, "longitudinal": -1.25,
            })).unwrap()),
        ]);
        assert!(!doors["p2"].mtr3_enabled);
        fixture.train.carriages[0].body_models[0].door_animations = doors.clone();
        fixture.save();
        let Fixture { root, container, train: _ } = fixture;
        drop(container);
        let mut container = Container::open(&root.join("project.mtrpack")).unwrap();
        let restored = load_trains(&mut container).unwrap();
        assert_eq!(restored[0].carriages[0].body_models[0].door_animations, doors);

        for format in ["obj", "mqo"] {
            let path = root.join(format!("animated-{format}.zip"));
            let report = export(&mut container, &path, &options("mtr4", format)).unwrap();
            assert!(report.warnings.is_empty());
            let files = unzip(&path);
            let parts: Vec<Value> = files.iter()
                .filter(|(name, _)| name.contains("/properties/vehicle/") && name.ends_with(".json"))
                .flat_map(|(_, bytes)| {
                    serde_json::from_slice::<Value>(bytes).unwrap()["parts"].as_array().unwrap().clone()
                })
                .collect();
            assert!(parts.iter().any(|part| {
                part["doorAnimationType"] == "PLUG_SLOW"
                    && part["doorXMultiplier"].as_f64() == Some(-2.0)
                    && part["doorZMultiplier"].as_f64() == Some(12.0)
            }));
            assert!(parts.iter().any(|part| {
                part["doorAnimationType"] == "STANDARD"
                    && part["doorXMultiplier"].as_f64() == Some(0.0)
                    && part["doorZMultiplier"].as_f64() == Some(-20.0)
            }));
            assert!(parts.iter().any(|part| part["doorZMultiplier"].as_f64() == Some(0.0)));
        }

        let path = root.join("animated-nte.zip");
        let report = export(&mut container, &path, &options("mtr3_nte", "obj")).unwrap();
        let door_warnings: Vec<_> = report.warnings.iter()
            .filter_map(|issue| issue.field.as_deref())
            .filter(|field| field.starts_with("models.doorAnimations"))
            .collect();
        assert_eq!(door_warnings, ["models.doorAnimations.mtr3BaseAnimation"]);
        let files = unzip(&path);
        let properties = files.iter()
            .find(|(name, _)| name.contains("/models/vehicle/") && name.ends_with(".json"))
            .map(|(_, bytes)| serde_json::from_slice::<Value>(bytes).unwrap())
            .unwrap();
        assert_eq!(properties["door_max"], 12);
        let mut offsets: Vec<_> = properties["parts"].as_array().unwrap().iter()
            .map(|part| part["door_offset"].as_str().unwrap())
            .collect();
        offsets.sort_unstable();
        assert_eq!(offsets, ["LEFT_POSITIVE", "none", "none", "none"]);
        drop(container);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn native_mtr3_door_animation_requires_opt_in() {
        use crate::domain::{DoorPreset, DoorSide};
        let mut fixture = Fixture::new();
        let asset = bbmodel_fixture(&mut fixture);
        let id = asset.parts[0].id.clone();
        let options = ExportOptions { bbmodel_format: "bbmodel".into(), ..options("mtr3_nte", "obj") };
        for (enabled, travel, offset) in [(false, 0, "none"), (true, 12, "RIGHT_NEGATIVE")] {
            fixture.train.carriages[0].body_models[0].door_animations.insert(id.clone(), DoorAnimation {
                side: DoorSide::Right,
                preset: DoorPreset::Standard,
                outward: 0.0,
                longitudinal: -0.75,
                mtr3_enabled: enabled,
            });
            fixture.save();
            let path = fixture.root.join(format!("native-door-{enabled}.zip"));
            let report = export(&mut fixture.container, &path, &options).unwrap();
            assert_eq!(report.warnings.iter().any(|issue| issue.field.as_deref() == Some("models.doorAnimations.mtr3BaseAnimation")), enabled);
            let files = unzip(&path);
            assert!(files.keys().any(|path| path.ends_with(".bbmodel")));
            let properties: Value = files.iter()
                .find(|(name, _)| name.contains("/properties/vehicle/") && name.ends_with(".json"))
                .map(|(_, bytes)| serde_json::from_slice(bytes).unwrap())
                .unwrap();
            assert_eq!(properties["door_max"], travel);
            assert_eq!(properties["parts"].as_array().unwrap().iter()
                .filter(|part| part["door_offset"] == offset).count(),
                if enabled { 1 } else { asset.parts.len() * 2 });
        }
        fixture.finish();
    }
    #[test]
    fn exports_exterior_translucency_in_each_targets_native_format() {
        let mut fixture = Fixture::new();
        fixture.train.carriages[0].body_models[0]
            .part_render_stages.insert("p2".into(), RenderStage::ExteriorTranslucent);
        fixture.save();
        for format in ["obj", "mqo"] {
            let path = fixture.root.join(format!("translucent-{format}.zip"));
            let report = export(&mut fixture.container, &path, &options("mtr4", format)).unwrap();
            assert!(report.warnings.is_empty());
            let stages: Vec<_> = unzip(&path).iter()
                .filter(|(name, _)| name.contains("/properties/vehicle/") && name.ends_with(".json"))
                .map(|(_, bytes)| serde_json::from_slice::<Value>(bytes).unwrap())
                .flat_map(|value| value["parts"].as_array().unwrap().clone())
                .map(|part| part["renderStage"].as_str().unwrap().to_owned())
                .collect();
            assert_eq!(stages.iter().filter(|stage| *stage == "EXTERIOR_TRANSLUCENT").count(), 1);
            assert!(stages.iter().any(|stage| stage == "EXTERIOR"));
            assert!(!stages.iter().any(|stage| stage == "INTERIOR_TRANSLUCENT"));
        }

        let path = fixture.root.join("translucent-nte.zip");
        let report = export(&mut fixture.container, &path, &options("mtr3_nte", "obj")).unwrap();
        assert!(report.warnings.is_empty());
        let files = unzip(&path);
        let (obj_path, obj) = files.iter().find(|(name, _)| name.ends_with(".obj")).unwrap();
        let obj = std::str::from_utf8(obj).unwrap();
        let batches: Vec<_> = obj.lines().filter_map(|line| line.strip_prefix("usemtl "))
            .filter(|name| name.ends_with("#exteriortranslucent"))
            .collect();
        assert_eq!(batches.len(), 1);
        assert!(obj.lines().any(|line| line == "usemtl material_0"));
        let mtl = std::str::from_utf8(&files[&obj_path.replace(".obj", ".mtl")]).unwrap();
        assert!(mtl.lines().any(|line| line.strip_prefix("newmtl ") == Some(batches[0])));
        let properties = files.iter()
            .find(|(name, _)| name.contains("/models/vehicle/") && name.ends_with(".json"))
            .map(|(_, bytes)| serde_json::from_slice::<Value>(bytes).unwrap())
            .unwrap();
        assert!(properties["parts"].as_array().unwrap().iter().all(|part| part["stage"] == "exterior"));
        fixture.finish();
    }

    #[test]
    fn nte_exterior_translucency_requires_obj_for_bbmodel_sources() {
        let mut fixture = Fixture::new();
        bbmodel_fixture(&mut fixture);
        fixture.train.carriages[0].body_models[0].render_stage = RenderStage::ExteriorTranslucent;
        fixture.save();
        let native = ExportOptions { bbmodel_format: "bbmodel".into(), ..options("mtr3_nte", "obj") };
        assert!(validate(&mut fixture.container, &native).unwrap().iter().any(|issue| {
            issue.severity == "error" && issue.field.as_deref() == Some("models.renderStage.nteRequiresObj")
        }));
        let converted = ExportOptions { bbmodel_format: "obj".into(), ..native };
        let path = fixture.root.join("converted.zip");
        export(&mut fixture.container, &path, &converted).unwrap();
        assert!(unzip(&path).iter().any(|(name, bytes)| {
            name.ends_with(".obj") && String::from_utf8_lossy(bytes).contains("#exteriortranslucent")
        }));
        fixture.finish();
    }
    #[test]
    fn transforms_match_xyz_euler_and_inverse_transpose_normals() {
        let old_layer: ModelLayer =
            serde_json::from_value(json!({"id":"old", "name":"Old", "assetId":"asset"})).unwrap();
        assert_eq!(old_layer.transform, ModelTransform::default());
        assert!(old_layer.hidden_parts.is_empty());
        let mut document = document();
        document.parts[0].normals = vec![[1.0, 1.0, 0.0]; 3];
        let mut layer = old_layer;
        layer.transform.translation = [10.0, 20.0, 30.0];
        layer.transform.rotation = [0.0, 0.0, std::f32::consts::FRAC_PI_2];
        layer.transform.scale = [2.0, 1.0, 1.0];
        layer.part_transforms.insert(
            "p".into(),
            ModelTransform {
                translation: [1.0, 0.0, 0.0],
                ..Default::default()
            },
        );
        apply_layer_edits(&mut document, &layer, false).unwrap();
        let part = &document.parts[0];
        assert_eq!(part.positions[0], [10.0, 22.0, 30.0]);
        assert!((part.normals[0][0] + 2.0 / 5.0f32.sqrt()).abs() < 0.00001);
        assert!((part.normals[0][1] - 1.0 / 5.0f32.sqrt()).abs() < 0.00001);
        assert_eq!(part.indices, [0, 1, 2]);
        let transform = ModelTransform { rotation: [std::f32::consts::FRAC_PI_2; 3], ..Default::default() };
        let rotation = crate::model_pose::ModelPose::new(&transform, [0.0; 3]).unwrap().rotate([1.0, 2.0, 3.0]);
        for (actual, expected) in rotation.into_iter().zip([3.0, -2.0, 1.0]) {
            assert!((actual - expected).abs() < 0.00001);
        }
        layer.transform.scale[0] = 0.0;
        assert!(layer.transform.validate().is_err());
        layer.transform.scale[0] = -1.0;
        assert!(layer.transform.validate().is_err());
        layer.transform.scale[0] = f32::NAN;
        assert!(layer.transform.validate().is_err());
    }

    #[test]
    fn both_exporters_apply_visibility_and_layer_and_part_transforms() {
        let mut fixture = Fixture::new();
        fixture.train.carriages[0].model_offset = [1.5, -2.25, 3.25];
        let body = &mut fixture.train.carriages[0].body_models[0];
        body.hidden_parts = vec!["p2".into(), "stale-part".into()];
        body.transform.translation = [10.0, 20.0, 30.0];
        body.transform.scale = [2.0, 3.0, 4.0];
        body.part_transforms.insert(
            "p".into(),
            ModelTransform {
                translation: [1.0, 0.0, 0.0],
                ..Default::default()
            },
        );
        let bogie = &mut fixture.train.carriages[0].bogie_1_models[0];
        bogie.visible = false;
        bogie.asset_id = "missing-but-hidden".into();
        fixture.save();
        for option in [
            options("mtr4", "obj"),
            options("mtr4", "mqo"),
            options("mtr3_nte", "obj"),
        ] {
            let output = fixture.root.join("visibility.zip");
            let option = ExportOptions {
                only_visible: true,
                ..option
            };
            export(&mut fixture.container, &output, &option).unwrap();
            let files = unzip(&output);
            let models: Vec<_> = files
                .iter()
                .filter(|(path, _)| path.ends_with(".obj") || path.ends_with(".mqo"))
                .collect();
            assert_eq!(models.len(), 1);
            let model = std::str::from_utf8(models[0].1).unwrap();
            if option.model_format == "mqo" {
                assert!(model.contains("-1050 1775 3325"), "{model}");
                assert_eq!(model.matches("Object ").count(), 1);
            } else {
                // Export coordinate conversion negates canonical X.
                assert!(model.contains("v -10.5 17.75 33.25"), "{model}");
                assert_eq!(
                    model.lines().filter(|line| line.starts_with("v ")).count(),
                    3
                );
                assert_eq!(
                    model.lines().filter(|line| line.starts_with("g ")).count(),
                    1
                );
            }
        }
        let body = &mut fixture.train.carriages[0].body_models[0];
        body.hidden_parts.push("p".into());
        fixture.save();
        assert!(validate(
            &mut fixture.container,
            &ExportOptions {
                only_visible: true,
                ..options("mtr4", "obj")
            }
        )
        .unwrap()
        .iter()
        .any(|issue| issue.field.as_deref() == Some("bodyModels")));
        fixture.finish();
    }

    #[test]
    fn export_includes_hidden_geometry_by_default() {
        let legacy: ExportOptions = serde_json::from_value(
            json!({"target":"mtr4", "minecraftVersion":"1.20.4", "modelFormat":"obj"}),
        )
        .unwrap();
        assert!(!legacy.only_visible);
        let mut fixture = Fixture::new();
        fixture.train.carriages[0].body_models[0]
            .transform
            .translation = [3.0, 4.0, 5.0];
        fixture.save();
        for option in [
            options("mtr4", "obj"),
            options("mtr4", "mqo"),
            options("mtr3_nte", "obj"),
        ] {
            let output = fixture.root.join("default-visibility.zip");
            export(&mut fixture.container, &output, &option).unwrap();
            let original = unzip(&output);
            fixture.train.carriages[0].body_models[0].hidden_parts = vec!["p".into(), "p2".into()];
            fixture.train.carriages[0].body_models[0].visible = false;
            fixture.train.carriages[0].bogie_1_models[0].visible = false;
            fixture.save();
            export(&mut fixture.container, &output, &option).unwrap();
            assert_eq!(original, unzip(&output));
            let visible_only = ExportOptions {
                only_visible: true,
                ..option
            };
            assert!(validate(&mut fixture.container, &visible_only)
                .unwrap()
                .iter()
                .any(|issue| issue.field.as_deref() == Some("bodyModels")));
            fixture.train.carriages[0].body_models[0]
                .hidden_parts
                .clear();
            fixture.train.carriages[0].body_models[0].visible = true;
            fixture.train.carriages[0].bogie_1_models[0].visible = true;
            fixture.save();
        }
        fixture.finish();
    }

    #[test]
    fn pack_versions_are_pinned() {
        assert_eq!(pack_format("mtr4", "1.20.4"), Some(22));
        assert_eq!(pack_format("mtr3_nte", "1.16.5"), Some(6));
        assert_eq!(pack_format("mtr3_nte", "1.21"), None);
    }
    #[test]
    fn obj_writer_keeps_groups() {
        let obj = write_obj(&document(), "test.mtl");
        assert!(obj.contains("g body_shell"));
        assert!(obj.contains("f 1 3 2"));
    }
    #[test]
    fn both_exporters_create_complete_archives() {
        let root = std::env::temp_dir().join(format!("mtr-export-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let project = root.join("test.mtrpack");
        let mut container = Container::create(&project, "Export Test").unwrap();
        let doc = document();
        let document_hash = container
            .put_blob(
                &rmp_serde::to_vec_named(&doc).unwrap(),
                "application/vnd.mtrpack.model+msgpack",
            )
            .unwrap();
        let source_hash = container.put_blob(b"model", "model/obj").unwrap();
        let preview_hash = container.put_blob(b"glTF", "model/gltf-binary").unwrap();
        let asset = AssetDefinition {
            id: "asset".into(),
            name: "Model".into(),
            source_format: ModelFormat::Obj,
            source_hash,
            document_hash,
            preview_hash,
            dependencies: vec![],
            parts: vec![],
            warnings: vec![],
            legacy_uv_correction: false,
        };
        let asset_hash = container
            .put_blob(
                &serde_json::to_vec(&asset).unwrap(),
                "application/vnd.mtrpack.asset+json",
            )
            .unwrap();
        container.index.assets.insert(asset.id.clone(), asset_hash);
        let mut train = TrainDefinition::new("Train", "train");
        train.mtr3_base_train_type = "sp1900".into();
        train.carriages[0].body_models.push(ModelLayer {
            id: "layer".into(),
            name: "Body".into(),
            asset_id: "asset".into(),
            flip_texture_v: false,
            visible: true,
            material_bindings: vec![],
            part_rules: BTreeMap::new(),
            hidden_parts: vec![],
            transform: Default::default(),
            part_transforms: BTreeMap::new(),
            render_stage: Default::default(),
            part_render_stages: BTreeMap::new(), mtr4_parts: BTreeMap::new(), gangway: None, barrier: None,
            door_animations: BTreeMap::new(),
        });
        let train_hash = container
            .put_blob(
                &serde_json::to_vec(&train).unwrap(),
                "application/vnd.mtrpack.train+json",
            )
            .unwrap();
        container.index.content.push(ContentEntry {
            id: train.id.clone(),
            kind: "train".into(),
            name: train.name.clone(),
            file: "content/train.json".into(),
            updated_at: 0,
            resources: vec![train_hash],
        });
        container.commit().unwrap();
        for options in [
            ExportOptions {
                target: "mtr4".into(),
                minecraft_version: "1.20.4".into(),
                model_format: "obj".into(),
                only_visible: false,
                mtr4_mesh_regions: false,
                bbmodel_format: String::new(),
            },
            ExportOptions {
                target: "mtr3_nte".into(),
                minecraft_version: "1.20.1".into(),
                model_format: "obj".into(),
                only_visible: false,
                mtr4_mesh_regions: false,
                bbmodel_format: String::new(),
            },
        ] {
            let output = root.join(format!("{}.zip", options.target));
            export(&mut container, &output, &options).unwrap();
            let mut archive = zip::ZipArchive::new(File::open(&output).unwrap()).unwrap();
            let mut mcmeta = String::new();
            archive
                .by_name("pack.mcmeta")
                .unwrap()
                .read_to_string(&mut mcmeta)
                .unwrap();
            assert!(mcmeta.contains("Export Test"));
            assert!(archive
                .by_name(if options.target == "mtr4" { MTR4_MANIFEST } else { "assets/export_test/mtr_custom_resources.json" })
                .is_ok());
        }
        drop(container);
        fs::remove_dir_all(root).unwrap();
    }
    struct Fixture {
        root: std::path::PathBuf,
        container: Container,
        train: TrainDefinition,
    }
    impl Fixture {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("mtr-export-contract-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&root).unwrap();
            let mut container =
                Container::create(&root.join("project.mtrpack"), "Export Test").unwrap();
            let mut doc = document();
            doc.parts[0].material = Some(0);
            doc.parts[0].texcoords = vec![[0.1, 0.2], [0.8, 0.3], [0.4, 0.9]];
            doc.parts[0].normals = vec![[0.0, 0.0, 1.0]; 3];
            doc.materials.push(ModelMaterial {
                id: "material".into(),
                name: "Paint".into(),
                color: [0.5, 1.0, 1.0, 1.0],
                texture: Some("paint.jpg".into()),
                properties: Default::default(),
            });
            let mut second = doc.parts[0].clone();
            second.id = "p2".into();
            second.material = Some(1);
            doc.parts.push(second);
            doc.materials.push(ModelMaterial {
                id: "solid".into(),
                name: "Solid".into(),
                color: [0.2, 0.3, 0.4, 1.0],
                texture: None,
                properties: Default::default(),
            });
            let mut jpeg = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(2, 2, image::Rgb([200, 100, 50]))
                .write_to(&mut jpeg, image::ImageFormat::Jpeg)
                .unwrap();
            let texture = container
                .put_blob(&jpeg.into_inner(), "image/jpeg")
                .unwrap();
            let document_hash = container
                .put_blob(
                    &rmp_serde::to_vec_named(&doc).unwrap(),
                    "application/vnd.mtrpack.model+msgpack",
                )
                .unwrap();
            let source_hash = container.put_blob(b"source", "model/obj").unwrap();
            let preview_hash = container.put_blob(b"preview", "model/gltf-binary").unwrap();
            let asset = AssetDefinition {
                id: "asset".into(),
                name: "Asset".into(),
                source_format: ModelFormat::Obj,
                source_hash,
                document_hash,
                preview_hash,
                dependencies: vec![crate::domain::AssetDependency {
                    name: "paint.jpg".into(),
                    hash: texture,
                    media_type: "image/jpeg".into(),
                }],
                parts: vec![],
                warnings: vec![],
                legacy_uv_correction: false,
            };
            let hash = container
                .put_blob(
                    &serde_json::to_vec(&asset).unwrap(),
                    "application/vnd.mtrpack.asset+json",
                )
                .unwrap();
            container.index.assets.insert("asset".into(), hash);
            let mut train = TrainDefinition::new("Test Train", "train");
            train.mtr3_base_train_type = "sp1900".into();
            let layer = ModelLayer {
                id: "body-layer".into(),
                name: "Body".into(),
                asset_id: "asset".into(),
                flip_texture_v: false,
                visible: true,
                material_bindings: vec![],
                part_rules: BTreeMap::new(),
                hidden_parts: vec![],
                transform: Default::default(),
                part_transforms: BTreeMap::new(),
                render_stage: Default::default(),
                part_render_stages: BTreeMap::new(), mtr4_parts: BTreeMap::new(), gangway: None, barrier: None,
                door_animations: BTreeMap::new(),
            };
            train.carriages[0].body_models.push(layer.clone());
            let mut bogie = layer;
            bogie.id = "bogie-layer".into();
            train.carriages[0].bogie_1_models.push(bogie);
            train.carriages[0].placement.preset = crate::domain::PlacementPreset::First;
            train.carriages[0].body_models[0].part_rules.insert(
                "p2".into(),
                crate::domain::CarPlacementRule {
                    preset: crate::domain::PlacementPreset::Last,
                    ..Default::default()
                },
            );
            let mut fixture = Self {
                root,
                container,
                train,
            };
            fixture.save();
            fixture
        }
        fn save(&mut self) {
            let hash = self
                .container
                .put_blob(
                    &serde_json::to_vec(&self.train).unwrap(),
                    "application/vnd.mtrpack.train+json",
                )
                .unwrap();
            self.container.index.content = vec![ContentEntry {
                id: self.train.id.clone(),
                kind: "train".into(),
                name: self.train.name.clone(),
                file: "train.json".into(),
                updated_at: 0,
                resources: vec![hash],
            }];
            self.container.commit().unwrap();
        }
        fn finish(self) {
            let Self {
                root, container, ..
            } = self;
            drop(container);
            fs::remove_dir_all(root).unwrap();
        }
    }
    fn bbmodel_fixture(fixture:&mut Fixture) -> AssetDefinition {
        let path=std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mtr4-4.0.5/bogie_1.bbmodel");
        let asset=crate::import_model_asset_into(&mut fixture.container,&path,&BTreeMap::new()).unwrap();
        let carriage=&mut fixture.train.carriages[0];
        for layer in carriage.body_models.iter_mut().chain(&mut carriage.bogie_1_models) {layer.asset_id=asset.id.clone();layer.part_rules.clear();}
        fixture.save();asset
    }
    #[test]
    fn blockbench_models_export_natively_or_as_obj_with_resolved_mtr4_resources() {
        let mut fixture=Fixture::new();let asset=bbmodel_fixture(&mut fixture);
        fixture.train.carriages[0].model_offset = [1.5, -2.25, 3.25];
        fixture.save();
        for choice in ["bbmodel","obj"] {
            let opt=ExportOptions {bbmodel_format:choice.into(),..options("mtr4","mqo")};
            assert!(validate(&mut fixture.container,&opt).unwrap().is_empty());
            let path=fixture.root.join(format!("{choice}.zip"));export(&mut fixture.container,&path,&opt).unwrap();let first=fs::read(&path).unwrap();export(&mut fixture.container,&path,&opt).unwrap();assert_eq!(first,fs::read(&path).unwrap());
            let files=unzip(&path);let manifest=read_json(&files, MTR4_MANIFEST);check_schema(&manifest,"customResources.json");
            for slot in ["models","bogie1Models"] {
                let entry=&manifest["vehicles"][0][slot][0];check_schema(entry,"vehicleModel.json");
                for key in ["modelResource","textureResource","modelPropertiesResource","positionDefinitionsResource"] {let(name,path)=entry[key].as_str().unwrap().split_once(':').unwrap();assert!(files.contains_key(&format!("assets/{name}/{path}")));}
                assert!(entry["modelResource"].as_str().unwrap().ends_with(&format!(".{choice}")));
                let model_path=entry["modelResource"].as_str().unwrap().replace(':',"/");let model=&files[&format!("assets/{model_path}")];
                if choice=="bbmodel" {
                    let model:Value=serde_json::from_slice(model).unwrap();assert_eq!(model["elements"].as_array().unwrap().len(),4);assert_eq!(model["textures"].as_array().unwrap().len(),1);assert!(model["textures"][0].get("source").is_none());assert!(model["textures"][0]["relative_path"].as_str().unwrap().starts_with("../../textures/vehicle/"));
                    let property=entry["modelPropertiesResource"].as_str().unwrap().replace(':',"/");let properties=read_json(&files,&format!("assets/{property}"));assert_eq!(properties["parts"][0]["names"][0],model["outliner"][0]["name"]);
                    assert_eq!(entry["flipTextureV"],false);
                    assert_eq!(model["elements"][0]["from"], json!([-11.0, -50.0, -84.0]));
                    assert_eq!(model["outliner"][0]["origin"], json!([-24.0, -36.0, -52.0]));
                } else {assert!(std::str::from_utf8(model).unwrap().contains("v 0.625 -2.3125 5.25"));}
            }
        }
        fixture.train.carriages[0].body_models[0].transform.translation=[1.0,0.0,0.0];fixture.save();
        let issues=validate(&mut fixture.container,&ExportOptions {bbmodel_format:"bbmodel".into(),..options("mtr4","obj")}).unwrap();assert!(issues.iter().any(|i|i.layer_id.as_deref()==Some("body-layer")&&i.message.contains("transforms")));
        assert!(validate(&mut fixture.container,&ExportOptions {bbmodel_format:"obj".into(),..options("mtr4","obj")}).unwrap().is_empty());
        assert_eq!(asset.source_format,ModelFormat::Bbmodel);fixture.finish();
    }
    #[test]
    fn mesh_regions_resolve_obj_and_mqo_objects_and_require_the_patched_runtime() {
        use crate::domain::Mtr4Part;
        let mut fixture = Fixture::new();
        let source = fixture.root.join("region_parts.obj");
        fs::write(&source, concat!(
            "o shell\nv 0 0 0\nv 1 0 0\nv 0 2 0\nf 1 2 3\n",
            "o floor\nv 0 1 0\nv 2 1.25 0\nv 0 1 3\nf 4 5 6\n",
            "o cover\nv 0 3 0\nv 2 3 0\nv 0 3 3\nf 7 8 9\n",
            "o doorway\nv 2 1 0\nv 3 1 0\nv 2 1 1\nf 10 11 12\n",
        )).unwrap();
        let asset = crate::import_model_asset_into(&mut fixture.container, &source, &BTreeMap::new()).unwrap();
        let layer = &mut fixture.train.carriages[0].body_models[0];
        layer.asset_id = asset.id;
        layer.part_rules.clear();
        layer.part_transforms.clear();
        layer.material_bindings.clear();
        for (name, kind) in [("floor", PartKind::Floor), ("cover", PartKind::WeatherCover), ("doorway", PartKind::Doorway)] {
            let part = asset.parts.iter().find(|part| part.name == name).unwrap();
            layer.mtr4_parts.insert(part.id.clone(), Mtr4Part {
                kind,
                positions: vec![[16.0, 0.0, 0.0]],
                flipped_positions: vec![[0.0, 0.0, 32.0]],
                ..Default::default()
            });
        }
        fixture.save();
        for format in ["obj", "mqo"] {
            let stable = options("mtr4", format);
            let stable_issues = validate(&mut fixture.container, &stable).unwrap();
            for field in ["models.meshFloor", "models.meshDoorway", "models.weatherCover"] {
                assert!(stable_issues.iter().any(|issue| issue.field.as_deref() == Some(field)));
            }
            let patched = ExportOptions { mtr4_mesh_regions: true, ..stable };
            let output = fixture.root.join(format!("{format}-regions.zip"));
            export(&mut fixture.container, &output, &patched).unwrap();
            let files = unzip(&output);
            let manifest = read_json(&files, MTR4_MANIFEST);
            let model = &manifest["vehicles"][0]["models"][0];
            let model_resource = model["modelResource"].as_str().unwrap();
            assert!(model_resource.ends_with(&format!(".{format}")));
            let geometry = std::str::from_utf8(&files[&resource_path(model_resource)]).unwrap();
            let properties = read_json(&files, &resource_path(model["modelPropertiesResource"].as_str().unwrap()));
            let positions = read_json(&files, &resource_path(model["positionDefinitionsResource"].as_str().unwrap()));
            let parts = properties["parts"].as_array().unwrap();
            assert!(parts.iter().any(|part| part["type"] == "NORMAL"));
            for kind in ["FLOOR", "DOORWAY", "WEATHER_COVER"] {
                let part = parts.iter().find(|part| part["type"] == kind).unwrap();
                let name = part["names"][0].as_str().unwrap();
                if format == "obj" {
                    assert!(geometry.contains(&format!("o {name}\ng {name}\n")));
                } else {
                    assert!(geometry.contains(&format!("Object \"{name}\" {{")));
                    assert!(geometry.lines().any(|line| line.trim() == "200 125 0"));
                }
                let definition = positions["positionDefinitions"].as_array().unwrap().iter()
                    .find(|definition| definition["name"] == part["positionDefinitions"][0]).unwrap();
                assert_eq!(definition["positions"][0]["x"], 16.0);
                assert_eq!(definition["positionsFlipped"][0]["z"], 32.0);
            }
        }
        fixture.finish();
    }

    #[test]
    fn native_vehicle_behavior_and_custom_signs_share_the_runtime_manifest() {
        use crate::domain::{DisplayOption, DisplayType, Mtr4Part, PartCondition};
        let mut fixture = Fixture::new();
        let mut visual_layer = fixture.train.carriages[0].body_models[0].clone();
        visual_layer.id = "obj-body".into();
        let asset = bbmodel_fixture(&mut fixture);
        let texture = solid_png([0.25, 0.5, 0.75, 1.0]).unwrap();
        let hash = fixture.container.put_blob(&texture, "image/png").unwrap();
        let carriage = &mut fixture.train.carriages[0];
        carriage.end_1.gangway = true;
        let layer = &mut carriage.body_models[0];
        layer.mtr4_parts.insert(asset.parts[0].id.clone(), Mtr4Part {
            kind: PartKind::Display,
            condition: PartCondition::OnRouteForwards,
            positions: vec![[0.0, 1.5, 2.0]],
            flipped_positions: vec![[0.0, 1.5, -2.0]],
            display_type: DisplayType::NextStationMtr,
            display_options: vec![DisplayOption::ScrollNormal],
            opening_until: 750,
            ..Default::default()
        });
        layer.gangway = Some(InterCarModel {
            width: 1.5, height: 2.25, y_offset: 1.0, z_offset: 0.5,
            textures: [Some(hash.clone()), None, None, None, None, None],
        });
        let collision_template = layer.clone();
        for (id, kind) in [("native-floor", PartKind::Floor), ("native-doorway", PartKind::Doorway)] {
            let mut collision_layer = collision_template.clone();
            collision_layer.id = id.into();
            collision_layer.gangway = None;
            collision_layer.mtr4_parts.insert(asset.parts[0].id.clone(), Mtr4Part { kind, ..Default::default() });
            carriage.body_models.push(collision_layer);
        }
        carriage.body_models.push(visual_layer);
        fixture.save();
        crate::content::append_document(&mut fixture.container, &SignDefinition {
            id: "sign".into(), revision: 1, export_id: "entrance".into(), name: "Entrance".into(),
            texture_hash: Some(hash), custom_text: "Entrance|Entry".into(),
            flip_custom_text: true, flip_texture: false, small: true, background_color: "182F48".into(),
        }).unwrap();
        let output = fixture.root.join("behavior-sign.zip");
        let native = ExportOptions { bbmodel_format: "bbmodel".into(), ..options("mtr4", "obj") };
        export(&mut fixture.container, &output, &native).unwrap();
        let files = unzip(&output);
        let manifest = read_json(&files, MTR4_MANIFEST);
        check_schema(&manifest, "customResources.json");
        assert!(manifest["vehicles"][0]["hasGangway1"].as_bool().unwrap());
        let model = &manifest["vehicles"][0]["models"][0];
        let models = manifest["vehicles"][0]["models"].as_array().unwrap();
        let mut contains_obj = false;
        let mut native_kinds = Vec::new();
        for model in models {
            let path = model["modelResource"].as_str().unwrap();
            if path.ends_with(".obj") { contains_obj = true; }
            if path.ends_with(".bbmodel") {
                let properties = read_json(&files, &resource_path(model["modelPropertiesResource"].as_str().unwrap()));
                native_kinds.push(properties["parts"][0]["type"].clone());
            }
        }
        assert!(contains_obj);
        assert_eq!(json!(native_kinds), json!(["DISPLAY", "FLOOR", "DOORWAY"]));
        let properties = read_json(&files, &resource_path(model["modelPropertiesResource"].as_str().unwrap()));
        let definitions = read_json(&files, &resource_path(model["positionDefinitionsResource"].as_str().unwrap()));
        let part = &properties["parts"][0];
        assert_eq!(part["type"], "DISPLAY");
        assert_eq!(part["condition"], "ON_ROUTE_FORWARDS");
        assert_eq!(part["displayType"], "NEXT_STATION_MTR");
        assert_eq!(part["displayOptions"], json!(["SCROLL_NORMAL"]));
        assert_eq!(part["renderUntilOpeningDoorTime"], 750);
        assert_eq!(part["positionDefinitions"][0], definitions["positionDefinitions"][1]["name"]);
        assert_eq!(definitions["positionDefinitions"][1]["positions"][0]["y"], 1.5);
        assert_eq!(definitions["positionDefinitions"][1]["positionsFlipped"][0]["z"], -2.0);
        assert_eq!(properties["gangwayWidth"], 1.5);
        assert!(files.contains_key(&resource_path(properties["gangwayInnerSideResource"].as_str().unwrap())));
        let sign = &manifest["signs"][0];
        assert_eq!(sign["customText"], "Entrance|Entry");
        assert_eq!(sign["backgroundColor"], "182F48");
        assert_eq!(files[&resource_path(sign["textureResource"].as_str().unwrap())], texture);
        let converted = validate(&mut fixture.container, &options("mtr4", "obj")).unwrap();
        assert!(converted.iter().any(|issue| issue.field.as_deref() == Some("models.partBehavior")));
        fixture.container.index.content.retain(|entry| entry.kind == "sign");
        export(&mut fixture.container, &output, &options("mtr4", "obj")).unwrap();
        let sign_only = read_json(&unzip(&output), MTR4_MANIFEST);
        assert_eq!(sign_only["signs"].as_array().unwrap().len(), 1);
        assert!(sign_only["vehicles"].as_array().unwrap().is_empty());
        fixture.finish();
    }

    #[test]
    fn native_mtr3_bbmodel_uses_one_model_and_atlas_with_bogie_offsets_and_part_rules() {
        let mut fixture=Fixture::new();let asset=bbmodel_fixture(&mut fixture);let id=asset.parts[0].id.clone();
        fixture.train.carriages[0].model_offset = [1.5, -2.25, 3.25];
        let mut rear=fixture.train.carriages[0].bogie_1_models[0].clone();rear.id="rear-bogie".into();fixture.train.carriages[0].bogie_2_models.push(rear);
        fixture.train.carriages[0].body_models[0].part_rules.insert(id,crate::domain::CarPlacementRule {preset:crate::domain::PlacementPreset::Last,..Default::default()});fixture.save();
        let opt=ExportOptions {bbmodel_format:"bbmodel".into(),..options("mtr3_nte","obj")};assert!(validate(&mut fixture.container,&opt).unwrap().is_empty());
        let path=fixture.root.join("native3.zip");export(&mut fixture.container,&path,&opt).unwrap();let files=unzip(&path);let ns=fixture.container.index.namespace.clone();let manifest=read_json(&files,&format!("assets/{ns}/mtr_custom_resources.json"));let train=&manifest["custom_trains"]["train"];
        assert!(train["model"].as_str().unwrap().ends_with(".bbmodel"));assert!(!train["model"].as_str().unwrap().contains('|'));
        let model_path=format!("assets/{}",train["model"].as_str().unwrap().replace(':',"/"));let model=read_json(&files,&model_path);
        assert_eq!(model["resolution"],json!({"width":186,"height":231}));assert_eq!(model["outliner"].as_array().unwrap().len(),3);assert_eq!(model["elements"].as_array().unwrap().len(),12);
        assert_eq!(model["elements"][4]["uv_offset"],json!([0,77]));assert_eq!(model["elements"][8]["uv_offset"],json!([0,154]));
        assert_eq!(model["elements"][0]["from"], json!([-11.0, -50.0, -84.0]));
        assert_eq!(model["elements"][4]["from"], json!([-11.0, -50.0, -196.0]));
        assert_eq!(model["elements"][8]["from"], json!([-11.0, -50.0, 28.0]));
        let properties=read_json(&files,&format!("assets/{}",train["model_properties"].as_str().unwrap().replace(':',"/")));
        assert_eq!(properties["parts"][0]["whitelisted_cars"],"-1");assert_eq!(properties["parts"][0]["blacklisted_cars"],"%1");
        for (part,root) in properties["parts"].as_array().unwrap().iter().zip(model["outliner"].as_array().unwrap()){assert_eq!(part["name"],root["name"]);}
        let texture=&files[&format!("assets/{}",train["texture_id"].as_str().unwrap().replace(':',"/"))];let image=image::load_from_memory(texture).unwrap();assert_eq!((image.width(),image.height()),(186,231));
        // Atlas assembly preserves each source texture without UV stretching.
        let original=image::load_from_memory(include_bytes!("../tests/fixtures/mtr4-4.0.5/bogie_1.png")).unwrap().to_rgba8();let atlas=image.to_rgba8();for y in [0,77,154]{assert_eq!(atlas.get_pixel(10,y+10),original.get_pixel(10,10));}
        fixture.train.carriages[0].body_models[0].asset_id="asset".into();fixture.train.carriages[0].body_models[0].part_rules.clear();fixture.save();
        assert!(validate(&mut fixture.container,&opt).unwrap().iter().any(|i|i.layer_id.as_deref()==Some("body-layer")&&i.message.contains("mixed-format")));
        fixture.finish();
    }
    #[test]
    fn native_bbmodel_choice_keeps_unrelated_obj_trains_on_the_obj_export_path() {
        let mut fixture=Fixture::new();bbmodel_fixture(&mut fixture);
        let mut other=TrainDefinition::new("OBJ Train","obj_train");other.mtr3_base_train_type="sp1900".into();
        let mut layer=fixture.train.carriages[0].body_models[0].clone();layer.asset_id="asset".into();other.carriages[0].body_models.push(layer);
        let hash=fixture.container.put_blob(&serde_json::to_vec(&other).unwrap(),"application/json").unwrap();
        fixture.container.index.content.push(ContentEntry {id:other.id.clone(),kind:"train".into(),name:other.name.clone(),file:"other.json".into(),updated_at:0,resources:vec![hash]});fixture.container.commit().unwrap();
        let opt=ExportOptions {bbmodel_format:"bbmodel".into(),..options("mtr3_nte","obj")};assert!(validate(&mut fixture.container,&opt).unwrap().is_empty());
        let path=fixture.root.join("mixed-project.zip");export(&mut fixture.container,&path,&opt).unwrap();let files=unzip(&path);
        let manifest=read_json(&files, &format!("assets/{}/mtr_custom_resources.json", fixture.container.index.namespace));
        assert!(manifest["custom_trains"]["train"]["model"].as_str().unwrap().ends_with(".bbmodel"));
        assert!(manifest["custom_trains"]["obj_train"]["model"].as_str().unwrap().contains(".obj|"));fixture.finish();
    }
    #[test]
    fn hidden_bbmodel_parts_do_not_force_visible_obj_trains_into_native_export() {
        let mut fixture=Fixture::new();let asset=bbmodel_fixture(&mut fixture);
        fixture.train.carriages[0].body_models[0].asset_id="asset".into();
        fixture.train.carriages[0].bogie_1_models[0].hidden_parts=asset.parts.iter().map(|part|part.id.clone()).collect();fixture.save();
        let opt=ExportOptions {bbmodel_format:"bbmodel".into(),only_visible:true,..options("mtr3_nte","obj")};assert!(validate(&mut fixture.container,&opt).unwrap().is_empty());
        let path=fixture.root.join("visible-obj.zip");export(&mut fixture.container,&path,&opt).unwrap();let files=unzip(&path);
        assert!(!files.keys().any(|path|path.ends_with(".bbmodel")));fixture.finish();
    }
    #[test]
    fn lab_pbr_exports_use_material_identity_and_preserve_imported_channels() {
        use crate::material::{MaterialProperties,TextureChannel as C};
        let mut fixture=Fixture::new();
        let (asset,doc)=load_asset(&mut fixture.container,"asset").unwrap();
        let mut layer=fixture.train.carriages[0].body_models[0].clone();
        layer.material_bindings.push(crate::domain::MaterialBinding{material_id:doc.materials[0].id.clone(),texture_asset_id:None,properties:MaterialProperties{roughness:Some(0.25),metalness:Some(1.0),..Default::default()}});
        let mut files=BTreeMap::new();
        let a=write_texture(&mut fixture.container,&asset,Some(&doc.materials[0]),"test","a",&layer,&mut files).unwrap();
        layer.material_bindings[0].properties.roughness=Some(0.9);
        layer.material_bindings[0].properties.lab_reflectance=Some(166);
        let b=write_texture(&mut fixture.container,&asset,Some(&doc.materials[0]),"test","b",&layer,&mut files).unwrap();
        assert_ne!(a,b,"Different PBR materials must not overwrite siblings of the same albedo");
        assert_eq!(crate::lab_pbr::decode(&files[&resource_path(&b).replace(".png","_s.png")]).unwrap().get_pixel(0,0)[1],166);
        for resource in [&a,&b] {let base=resource_path(resource);let spec=base.replace(".png","_s.png");let n=base.replace(".png","_n.png");assert_eq!(crate::lab_pbr::decode(&files[&base]).unwrap().dimensions(),crate::lab_pbr::decode(&files[&spec]).unwrap().dimensions());assert!(files.contains_key(&n));}
        let spec=crate::lab_pbr::png(&image::RgbaImage::from_pixel(2,2,image::Rgba([60,231,200,254]))).unwrap();
        let normal=crate::lab_pbr::png(&image::RgbaImage::from_pixel(2,2,image::Rgba([100,140,180,22]))).unwrap();
        let sh=fixture.container.put_blob(&spec,"image/png").unwrap();let nh=fixture.container.put_blob(&normal,"image/png").unwrap();
        layer.material_bindings[0].properties.maps=BTreeMap::from([(C::LabSpecular,sh),(C::LabNormal,nh)]);
        fixture.train.carriages[0].body_models[0]=layer;fixture.save();
        for option in [options("mtr4","obj"),options("mtr4","mqo"),options("mtr3_nte","obj")] {
            let path=fixture.root.join("lab.zip");export(&mut fixture.container,&path,&option).unwrap();let files=unzip(&path);
            assert_eq!(files["texture.properties"],b"format=lab-pbr/1.3\n");
            assert!(files.iter().any(|(p,b)|p.ends_with("_s.png")&&crate::lab_pbr::decode(b).unwrap().get_pixel(0,0).0==[60,231,200,254]));
            assert!(files.iter().any(|(p,b)|p.ends_with("_n.png")&&crate::lab_pbr::decode(b).unwrap().get_pixel(0,0).0==[100,140,180,22]));
            for (p,b) in &files {if p.ends_with(".mtl") {let m=std::str::from_utf8(b).unwrap();assert!(!m.contains("\nPr ")&&!m.contains("\nPm "));}}
        }
        fixture.finish();
    }

    #[test]
    fn native_bbmodel_lab_atlas_follows_color_uv_layout() {
        let mut fixture=Fixture::new();bbmodel_fixture(&mut fixture);
        let layer=&mut fixture.train.carriages[0].bogie_1_models[0];
        layer.material_bindings.push(crate::domain::MaterialBinding{material_id:"material-0".into(),texture_asset_id:None,properties:crate::material::MaterialProperties{roughness:Some(0.25),..Default::default()}});
        // Use the imported material's actual stable id.
        let (_,doc)=load_asset(&mut fixture.container,&fixture.train.carriages[0].bogie_1_models[0].asset_id).unwrap();
        fixture.train.carriages[0].bogie_1_models[0].material_bindings[0].material_id=doc.materials[0].id.clone();
        let spec=crate::lab_pbr::png(&image::RgbaImage::from_pixel(2,2,image::Rgba([60,231,200,0]))).unwrap();
        let hash=fixture.container.put_blob(&spec,"image/png").unwrap();
        fixture.train.carriages[0].bogie_1_models[0].material_bindings[0].properties.maps.insert(crate::material::TextureChannel::LabSpecular,hash);
        fixture.save();
        for target in ["mtr4","mtr3_nte"] {
            let path=fixture.root.join("native-lab.zip");let option=ExportOptions{bbmodel_format:"bbmodel".into(),..options(target,"obj")};export(&mut fixture.container,&path,&option).unwrap();
            let files=unzip(&path);let (name,bytes)=files.iter().find(|(p,b)|p.ends_with("_s.png")&&crate::lab_pbr::decode(b).unwrap().pixels().any(|p|p.0==[60,231,200,0])).unwrap();
            let spec=crate::lab_pbr::decode(bytes).unwrap();let base=crate::lab_pbr::decode(&files[&name.replace("_s.png",".png")]).unwrap();assert_eq!(base.dimensions(),spec.dimensions());
        }
        fixture.finish();
    }

    #[test]
    fn baked_lab_uv_flip_mirrors_the_samples_and_tangent_normal() {
        use crate::material::TextureChannel;
        let mut fixture = Fixture::new();
        let (asset, doc) = load_asset(&mut fixture.container, "asset").unwrap();
        let mut layer = fixture.train.carriages[0].body_models[0].clone();
        let normal = image::RgbaImage::from_fn(1, 2, |_, y| {
            if y == 0 { image::Rgba([120, 140, 153, 25]) } else { image::Rgba([100, 151, 130, 41]) }
        });
        let hash = fixture.container.put_blob(&crate::lab_pbr::png(&normal).unwrap(),"image/png").unwrap();
        layer.material_bindings.push(crate::domain::MaterialBinding {
            material_id: doc.materials[0].id.clone(),
            texture_asset_id: None,
            properties: crate::material::MaterialProperties {
                maps: BTreeMap::from([(TextureChannel::LabNormal, hash)]),
                ..Default::default()
            },
        });
        layer.flip_texture_v = true;
        let (_, maps) = pbr_texture_bundle(&mut fixture.container, &asset, Some(&doc.materials[0]), &layer, true).unwrap();
        let normal = crate::lab_pbr::decode(&maps.unwrap()[0]).unwrap();
        assert_eq!(normal.get_pixel(0, 0).0, [100, 104, 130, 41]);
        assert_eq!(normal.get_pixel(0, normal.height()-1).0, [120, 115, 153, 25]);
        fixture.finish();
    }

    fn options(target: &str, format: &str) -> ExportOptions {
        ExportOptions {
            target: target.into(),
            minecraft_version: if target == "mtr4" { "1.20.4" } else { "1.20.1" }.into(),
            model_format: format.into(),
            only_visible: false,
            mtr4_mesh_regions: false,
            bbmodel_format: String::new(),
        }
    }
    fn unzip(path: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut archive = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
        let mut files = BTreeMap::new();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            files.insert(entry.name().into(), bytes);
        }
        files
    }
    fn resource_path(resource: &str) -> String {
        let (namespace, path) = resource.split_once(':').unwrap();
        format!("assets/{namespace}/{path}")
    }
    fn read_json(files: &BTreeMap<String, Vec<u8>>, path: &str) -> Value {
        serde_json::from_slice(&files[path]).unwrap()
    }
    // The pinned official schemas use primitive types, local references, required fields and enum annotations.
    fn check_schema(value: &Value, name: &str) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mtr4-4.0.5");
        let schema: Value = serde_json::from_slice(&fs::read(root.join(name)).unwrap()).unwrap();
        check_schema_node(value, &schema, &root);
    }
    fn check_schema_node(value: &Value, schema: &Value, root: &Path) {
        if let Some(reference) = schema["$ref"].as_str() {
            if reference.ends_with(".json") {
                let schema: Value =
                    serde_json::from_slice(&fs::read(root.join(reference)).unwrap()).unwrap();
                check_schema_node(value, &schema, root);
            } else if let Some(enumeration) = schema["typeScriptEnum"].as_str() {
                assert!(
                    enumeration.split('|').any(|v| Some(v) == value.as_str()),
                    "Invalid enum {value}"
                );
            }
        }
        if let Some(required) = schema["required"].as_array() {
            for field in required {
                assert!(
                    value.get(field.as_str().unwrap()).is_some(),
                    "Missing schema field {field}"
                );
            }
        }
        match schema["type"].as_str() {
            Some("object") => {
                assert!(value.is_object());
                if let Some(properties) = schema["properties"].as_object() {
                    for (key, field) in properties {
                        if let Some(data) = value.get(key) {
                            check_schema_node(data, field, root);
                        }
                    }
                }
            }
            Some("array") => {
                for item in value.as_array().expect("array") {
                    check_schema_node(item, &schema["items"], root);
                }
            }
            Some("string") => assert!(value.is_string()),
            Some("boolean") => assert!(value.is_boolean()),
            Some("number") | Some("integer") => {
                let n = value.as_f64().expect("number");
                if schema["type"] == "integer" {
                    assert!(n.fract() == 0.0);
                }
                if let Some(min) = schema["minimum"].as_f64() {
                    assert!(n >= min);
                }
            }
            _ => (),
        }
    }
    #[test]
    fn archives_match_upstream_contract_and_resolve_all_resources() {
        let mut fixture = Fixture::new();
        let cover = solid_png([0.1, 0.2, 0.3, 1.0]).unwrap();
        fixture.container.index.cover_hash =
            Some(fixture.container.put_blob(&cover, "image/png").unwrap());
        for option in [
            options("mtr4", "obj"),
            options("mtr4", "mqo"),
            options("mtr3_nte", "obj"),
        ] {
            let output = fixture.root.join("output.zip");
            export(&mut fixture.container, &output, &option).unwrap();
            let files = unzip(&output);
            assert!(files.contains_key("pack.png"));
            for (path, bytes) in &files {
                assert!(!path.contains(".."));
                if path.ends_with(".png") {
                    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
                    image::load_from_memory(bytes).unwrap();
                }
            }
            for (path, bytes) in &files {
                if path.ends_with(".mtl") {
                    for line in std::str::from_utf8(bytes)
                        .unwrap()
                        .lines()
                        .filter_map(|line| line.strip_prefix("map_Kd "))
                    {
                        if line != "default.png" {
                            assert!(files.contains_key(&resource_path(line)));
                        }
                    }
                }
            }
            let manifest_path = if option.target == "mtr4" { MTR4_MANIFEST } else { "assets/export_test/mtr_custom_resources.json" };
            let manifest = read_json(&files, manifest_path);
            if option.target == "mtr4" {
                check_schema(&manifest, "customResources.json");
                let vehicle = &manifest["vehicles"][0];
                assert_eq!(vehicle["bogie1Position"], 7.0);
                assert_eq!(vehicle["models"].as_array().unwrap().len(), 2);
                for model in vehicle["models"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .chain(vehicle["bogie1Models"].as_array().unwrap())
                {
                    for field in [
                        "modelResource",
                        "textureResource",
                        "modelPropertiesResource",
                        "positionDefinitionsResource",
                    ] {
                        assert!(files.contains_key(&resource_path(model[field].as_str().unwrap())));
                    }
                    assert_eq!(model["flipTextureV"], true);
                    let properties = read_json(
                        &files,
                        &resource_path(model["modelPropertiesResource"].as_str().unwrap()),
                    );
                    check_schema(&properties, "modelProperties.json");
                    let positions = read_json(
                        &files,
                        &resource_path(model["positionDefinitionsResource"].as_str().unwrap()),
                    );
                    check_schema(&positions, "positionDefinitions.json");
                    assert_eq!(
                        positions["positionDefinitions"][0]["positions"][0],
                        json!({"x":0,"y":0,"z":0})
                    );
                    let model_text = String::from_utf8(
                        files[&resource_path(model["modelResource"].as_str().unwrap())].clone(),
                    )
                    .unwrap();
                    for part in properties["parts"].as_array().unwrap() {
                        assert_eq!(part["positionDefinitions"], json!(["origin"]));
                        assert!(model_text.contains(part["names"][0].as_str().unwrap()));
                    }
                    if option.model_format == "mqo" {
                        assert!(model_text.contains("UV("));
                        assert!(model_text.contains("tex(\"default.png\")"));
                    }
                }
            } else {
                let train = &manifest["custom_trains"]["train"];
                let segments: Vec<_> = train["model"].as_str().unwrap().split('|').collect();
                assert_eq!(segments.len(), 2);
                assert_eq!(segments[1], "1;%1;");
                let obj = String::from_utf8(files[&resource_path(segments[0])].clone()).unwrap();
                assert!(obj.contains("v -0 0 7"));
                assert!(obj.contains("vt 0.1 0.8"));
                let properties = read_json(
                    &files,
                    &resource_path(train["model_properties"].as_str().unwrap()),
                );
                let mut names = BTreeSet::new();
                for part in properties["parts"].as_array().unwrap() {
                    let name = part["name"].as_str().unwrap();
                    assert!(names.insert(name));
                    assert_eq!(part["positions"], json!([[0, 0]]));
                    assert!(obj.contains(&format!("g {}\n", name.split('/').last().unwrap())));
                }
                assert_eq!(names.len(), 4);
                assert!(properties["parts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|part| part["whitelisted_cars"] == "-1"));
            }
            let first = fs::read(&output).unwrap();
            fixture.train.preview_consist[0].reversed = true;
            fixture.save();
            export(&mut fixture.container, &output, &option).unwrap();
            assert_eq!(
                first,
                fs::read(&output).unwrap(),
                "Preview changes must not change exported bytes"
            );
        }
        fixture.finish();
    }
    #[test]
    fn texture_bindings_normalize_images_and_apply_tint_once() {
        let mut fixture = Fixture::new();
        let (asset, document) = load_asset(&mut fixture.container, "asset").unwrap();
        let mut layer = fixture.train.carriages[0].body_models[0].clone();
        let original = texture_bytes(
            &mut fixture.container,
            &asset,
            Some(&document.materials[0]),
            &layer,
            false,
        )
        .unwrap();
        let image = image::load_from_memory(&original).unwrap().to_rgba8();
        assert!((image.get_pixel(0, 0)[0] as i32 - 100).abs() < 3);
        let replacement = solid_png([1.0, 0.0, 0.0, 1.0]).unwrap();
        let hash = fixture
            .container
            .put_blob(&replacement, "image/png")
            .unwrap();
        layer
            .material_bindings
            .push(crate::domain::MaterialBinding {
                material_id: "material".into(),
                texture_asset_id: Some(hash),
                properties: Default::default(),
            });
        let replaced = texture_bytes(
            &mut fixture.container,
            &asset,
            Some(&document.materials[0]),
            &layer,
            false,
        )
        .unwrap();
        assert_eq!(
            image::load_from_memory(&replaced)
                .unwrap()
                .to_rgba8()
                .get_pixel(0, 0)
                .0,
            [128, 0, 0, 255]
        );
        let lab = texture_bytes(&mut fixture.container, &asset, Some(&document.materials[0]), &layer, true).unwrap();
        assert_eq!(crate::lab_pbr::decode(&lab).unwrap().get_pixel(0, 0).0, [188, 0, 0, 255]);
        fixture.finish();
    }
    #[test]
    fn validation_reports_model_location_and_blocks_incompatible_data() {
        let mut fixture = Fixture::new();
        fixture.train.carriages[0].body_models[0]
            .material_bindings
            .push(crate::domain::MaterialBinding {
                material_id: "material".into(),
                texture_asset_id: Some("missing".into()),
                properties: Default::default(),
            });
        fixture.save();
        let issues = validate(&mut fixture.container, &options("mtr4", "obj")).unwrap();
        assert!(issues
            .iter()
            .any(|issue| issue.layer_id.as_deref() == Some("body-layer")
                && issue.field.as_deref() == Some("materialBindings")));
        assert!(export(
            &mut fixture.container,
            &fixture.root.join("invalid.zip"),
            &options("mtr4", "obj")
        )
        .is_err());
        fixture.train.carriages[0].body_models[0]
            .material_bindings
            .clear();
        let duplicate = fixture.train.carriages[0].clone();
        fixture.train.carriages.push(duplicate);
        fixture.save();
        assert!(validate(&mut fixture.container, &options("mtr4", "obj"))
            .unwrap()
            .iter()
            .any(|i| i.field.as_deref() == Some("exportId")));
        fixture.train.carriages.pop();
        fixture.train.carriages[0].end_1.gangway = true;
        fixture.save();
        assert!(
            validate(&mut fixture.container, &options("mtr3_nte", "obj"))
                .unwrap()
                .iter()
                .any(|i| i.field.as_deref() == Some("mtr3Compatibility"))
        );
        fixture.finish();
    }
    #[test]
    fn unsafe_zip_paths_never_replace_the_destination() {
        let root = std::env::temp_dir().join(format!("mtr-zip-safety-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let output = root.join("pack.zip");
        fs::write(&output, b"existing").unwrap();
        assert!(write_zip(&output, &BTreeMap::from([("../evil".into(), vec![1])])).is_err());
        assert_eq!(fs::read(&output).unwrap(), b"existing");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn obj_channels_and_mqo_scale_uvs_round_trip() {
        let mut doc = document();
        let mut with_uv = doc.parts[0].clone();
        with_uv.id = "second".into();
        with_uv.name = "second".into();
        with_uv.texcoords = vec![[0.1, 0.2], [0.8, 0.3], [0.4, 0.9]];
        with_uv.normals = vec![[0.0, 0.0, 1.0]; 3];
        doc.parts.push(with_uv);
        let obj = write_obj(&doc, "test.mtl");
        assert!(obj.contains("f 4/1/1 6/3/3 5/2/2"));
        let mqo = write_mqo(&doc);
        assert!(mqo.contains("-100 0 0"));
        assert!(mqo.contains("UV(0.1 0.2 0.8 0.3 0.4 0.9)"));
    }
}
