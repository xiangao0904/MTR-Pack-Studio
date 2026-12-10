use super::*;
use std::collections::BTreeMap;

#[test]
fn shared_carriages_sync_both_directions_and_keep_local_placement() {
    let root = std::env::temp_dir().join(format!("mtr-shared-{}", Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let path = root.join("shared.mtrpack");
    let mut container = Container::create(&path, "Shared").unwrap();
    let source = TrainDefinition::new("Source", "source");
    let mut receiver = TrainDefinition::new("Receiver", "receiver");
    for train in [&source, &receiver] {
        container.index.content.push(ContentEntry {
            id: train.id.clone(), kind: "train".into(), name: train.name.clone(),
            file: format!("content/trains/{}.json", train.id), updated_at: 0, resources: vec![],
        });
        let index = container.index.content.len() - 1;
        write_document(&mut container, index, train).unwrap();
    }
    let previous = receiver.clone();
    let mut linked = source.carriages[0].clone();
    linked.shared_id = Some(linked.id.clone());
    linked.id = receiver.carriages[0].id.clone();
    linked.placement.preset = domain::PlacementPreset::Last;
    receiver.carriages[0] = linked;
    write_train_and_references(&mut container, 1, &receiver, &previous).unwrap();

    let mut source = read_document::<TrainDefinition>(&mut container, 0).unwrap();
    let previous = source.clone();
    source.carriages[0].width = 3.4;
    write_train_and_references(&mut container, 0, &source, &previous).unwrap();
    let mut receiver = read_document::<TrainDefinition>(&mut container, 1).unwrap();
    assert_eq!(receiver.carriages[0].width, 3.4);
    assert_eq!(receiver.carriages[0].placement.preset, domain::PlacementPreset::Last);

    let previous = receiver.clone();
    receiver.carriages[0].name = "Updated cab".into();
    write_train_and_references(&mut container, 1, &receiver, &previous).unwrap();
    container.commit().unwrap();
    drop(container);
    let mut reopened = Container::open(&path).unwrap();
    let source = read_document::<TrainDefinition>(&mut reopened, 0).unwrap();
    assert_eq!(source.carriages[0].name, "Updated cab");
    assert_eq!(source.carriages[0].placement.preset, domain::PlacementPreset::All);
    drop(reopened);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn train_model_replacement_writes_one_revision_and_keeps_the_layer_position() {
    let root = std::env::temp_dir().join(format!("mtr-replace-{}", Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let path = root.join("replace.mtrpack");
    let mut container = Container::create(&path, "Replace").unwrap();
    let mut train = TrainDefinition::new("Train", "train");
    container.index.content.push(ContentEntry {
        id: train.id.clone(), kind: "train".into(), name: train.name.clone(),
        file: format!("content/trains/{}.json", train.id), updated_at: 0, resources: vec![],
    });
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/studio-train");
    let body = import_model_asset_into(&mut container, &fixtures.join("body.obj"), &BTreeMap::new()).unwrap();
    let bogie = import_model_asset_into(&mut container, &fixtures.join("bogie.obj"), &BTreeMap::new()).unwrap();
    let mut first = new_model_layer(&body);
    first.name = "Named layer".into();
    first.visible = false;
    first.hidden_parts = vec![bogie.parts[0].id.clone(), "missing-part".into()];
    first.part_rules.insert("missing-part".into(), Default::default());
    let second = new_model_layer(&body);
    train.carriages[0].body_models = vec![first.clone(), second.clone()];
    write_document(&mut container, 0, &train).unwrap();
    container.commit().unwrap();
    let target = |replace_layer_id| TrainModelTarget {
        train_id: &train.id, carriage_id: &train.carriages[0].id, slot: "body", replace_layer_id: Some(replace_layer_id),
    };
    assert!(import_model_into(&mut container, target("missing-layer"), fixtures.join("bogie.obj").to_str().unwrap(), &BTreeMap::new(), Some(train.revision)).is_err());
    assert_eq!(read_document::<TrainDefinition>(&mut container, 0).unwrap(), train);

    let result = edit_train_model(&mut container, target(&first.id), Some(train.revision), RevisionCheck::Save, |container| {
        read_asset(container, &bogie.id)
    }).unwrap();
    assert_eq!(result.train.revision, train.revision + 1);
    assert_eq!(result.layer_id, first.id);
    let layers = &result.train.carriages[0].body_models;
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].name, first.name);
    assert!(!layers[0].visible);
    assert_eq!(layers[0].asset_id, bogie.id);
    assert_eq!(layers[0].hidden_parts, vec![bogie.parts[0].id.clone()]);
    assert!(layers[0].part_rules.is_empty());
    assert_eq!(layers[1], second);

    let result = import_model_into(&mut container, target(&first.id), fixtures.join("body.obj").to_str().unwrap(), &BTreeMap::new(), Some(result.train.revision)).unwrap();
    assert_eq!(result.train.revision, train.revision + 2);
    assert_eq!(result.train.carriages[0].body_models[0].asset_id, body.id);
    drop(container);
    let mut reopened = Container::open(&path).unwrap();
    assert_eq!(read_document::<TrainDefinition>(&mut reopened, 0).unwrap(), result.train);
    drop(reopened);
    fs::remove_dir_all(root).unwrap();
}

fn glb_json(bytes: &[u8]) -> serde_json::Value {
    let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + length]).unwrap()
}

#[test]
fn preview_cache_reuses_recent_entries_and_stays_bounded() {
    let mut cache = PreviewCache::default();
    cache.insert("first".into(), vec![1]);
    cache.insert("second".into(), vec![2]);
    assert_eq!(cache.get("first"), Some(vec![1]));
    for index in 0..PREVIEW_CACHE_MAX_ENTRIES - 1 {
        cache.insert(format!("new-{index}"), vec![3]);
    }
    assert_eq!(cache.get("second"), None);
    assert_eq!(cache.get("first"), Some(vec![1]));
    assert_eq!(cache.entries.len(), PREVIEW_CACHE_MAX_ENTRIES);
    cache.insert("large".into(), vec![0; PREVIEW_CACHE_MAX_BYTES + 1]);
    assert_eq!(cache.get("large"), None);
    assert!(cache.bytes <= PREVIEW_CACHE_MAX_BYTES);
}

#[test]
fn valid_png_bytes_are_reused_without_reencoding() {
    let mut output=std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2,2,image::Rgba([12,34,56,78])).write_to(&mut output,image::ImageFormat::Png).unwrap();
    let bytes=output.into_inner();
    assert_eq!(normalize_png(&bytes).unwrap(),bytes);
    assert!(normalize_png(&bytes[..bytes.len()/2]).is_err());
}

#[test]
fn asset_catalog_recovers_model_textures_and_reuses_identical_imports() {
    let root=std::env::temp_dir().join(format!("mtr-assets-{}",Uuid::new_v4()));fs::create_dir_all(&root).unwrap();
    let mut png=std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2,3,image::Rgba([20,30,40,255])).write_to(&mut png,image::ImageFormat::Png).unwrap();
    fs::write(root.join("paint.png"),png.into_inner()).unwrap();
    fs::write(root.join("body.mtl"),"newmtl paint\nmap_Kd paint.png\n").unwrap();
    let source=root.join("body.obj");
    fs::write(&source,"mtllib body.mtl\no shell\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl paint\nf 1/1 2/2 3/3\n").unwrap();
    let path=root.join("assets.mtrpack");let mut container=Container::create(&path,"Assets").unwrap();
    let first=import_model_asset_into(&mut container,&source,&BTreeMap::new()).unwrap();
    let second=import_model_asset_into(&mut container,&source,&BTreeMap::new()).unwrap();
    assert_eq!(first.id,second.id);assert_eq!(container.index.assets.len(),1);
    let paint_hash=&first.dependencies.iter().find(|dependency| dependency.name=="paint.png").unwrap().hash;
    assert_eq!(container.index.texture_dimensions.get(paint_hash),Some(&[2,3]));
    let mut thumbnail=std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(240,160,image::Rgba([40,50,60,255])).write_to(&mut thumbnail,image::ImageFormat::Png).unwrap();
    let thumbnail_hash=container.put_blob(&thumbnail.into_inner(),"image/png").unwrap();
    container.index.asset_thumbnail_hashes.insert(first.id.clone(),thumbnail_hash.clone());
    let mut train=TrainDefinition::new("Train","train");train.carriages[0].body_models.push(new_model_layer(&first));
    container.index.content.push(ContentEntry{id:train.id.clone(),kind:"train".into(),name:train.name.clone(),file:"train.json".into(),updated_at:0,resources:vec![]});
    write_document(&mut container,0,&train).unwrap();container.commit().unwrap();
    container.index.texture_names.clear(); // Earlier projects had no explicit texture catalog.
    let catalog=asset_catalog(&mut container).unwrap();
    assert_eq!(catalog.models.len(),1);assert_eq!(catalog.models[0].references.len(),1);
    assert_eq!(catalog.models[0].thumbnail_hash.as_deref(),Some(thumbnail_hash.as_str()));
    assert_eq!(catalog.textures.len(),1);assert_eq!((catalog.textures[0].width,catalog.textures[0].height),(2,3));
    container.commit().unwrap();drop(container);
    let mut reopened=Container::open(&path).unwrap();
    assert_eq!(reopened.index.texture_dimensions.get(paint_hash),Some(&[2,3]));
    reopened.index.texture_dimensions.clear(); // Older projects fall back to reading image headers.
    let catalog=asset_catalog(&mut reopened).unwrap();assert_eq!(catalog.textures.len(),1);assert_eq!(catalog.models[0].thumbnail_hash.as_deref(),Some(thumbnail_hash.as_str()));
    assert_eq!(reopened.index.texture_dimensions.get(paint_hash),Some(&[2,3]));
    drop(reopened);fs::remove_dir_all(root).unwrap();
}

#[test]
fn metasequoia_obj_uvs_keep_their_top_left_origin_in_preview() {
    let root=std::env::temp_dir().join(format!("mtr-uv-origin-{}",Uuid::new_v4()));fs::create_dir_all(&root).unwrap();
    let path=root.join("model.obj");
    let geometry="v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0.25 0.1\nvt 0.75 0.1\nvt 0.25 0.9\nf 1/1 2/2 3/3\n";
    let preview_v=|document:&model::ModelDocument, flip_texture_v: bool| {
        let glb=model::to_glb_with_uv_orientation(document, &BTreeMap::new(), document.flip_v(flip_texture_v)).unwrap();
        let json=glb_json(&glb);
        let accessor=json["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"].as_u64().unwrap() as usize;
        let view=json["accessors"][accessor]["bufferView"].as_u64().unwrap() as usize;
        let offset=json["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;
        let start=28+u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize+offset+4;
        f32::from_le_bytes(glb[start..start+4].try_into().unwrap())
    };
    fs::write(&path,format!("# Created by Metasequoia\n{geometry}")).unwrap();
    let top_left=model::parse(&path,&BTreeMap::new()).unwrap();
    assert!(top_left.uv_origin_top_left);
    assert!((preview_v(&top_left, false)-0.1).abs()<1e-6);
    assert!((preview_v(&top_left, true)-0.9).abs()<1e-6);
    assert!(!top_left.flip_v(false));assert!(top_left.flip_v(true));
    fs::write(&path,geometry).unwrap();
    let conventional=model::parse(&path,&BTreeMap::new()).unwrap();
    assert!(!conventional.uv_origin_top_left);
    assert!((preview_v(&conventional, false)-0.9).abs()<1e-6);
    assert!((preview_v(&conventional, true)-0.1).abs()<1e-6);
    assert!(conventional.flip_v(false));assert!(!conventional.flip_v(true));
    let mut legacy=serde_json::to_value(&conventional).unwrap();legacy.as_object_mut().unwrap().remove("uvOriginTopLeft");
    assert!(!serde_json::from_value::<model::ModelDocument>(legacy).unwrap().uv_origin_top_left);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn existing_metasequoia_assets_get_uv_correction_without_reimport() {
    let root=std::env::temp_dir().join(format!("mtr-legacy-uv-{}",Uuid::new_v4()));fs::create_dir_all(&root).unwrap();
    let mut container=Container::create(&root.join("legacy.mtrpack"),"Legacy").unwrap();
    let source_hash=container.put_blob(b"# Created by Metasequoia\nv 0 0 0\n","model/obj").unwrap();
    let document=model::ModelDocument {parts:vec![],materials:vec![],warnings:vec![],uv_origin_top_left:false};
    let document_hash=container.put_blob(&rmp_serde::to_vec_named(&document).unwrap(),"application/vnd.mtrpack.model+msgpack").unwrap();
    let mut asset=AssetDefinition{id:"legacy".into(),name:"Legacy".into(),source_format:domain::ModelFormat::Obj,source_hash,document_hash,preview_hash:String::new(),dependencies:vec![],parts:vec![],warnings:vec![],legacy_uv_correction:false};
    enrich_model_asset(&mut container, &mut asset, &document).unwrap();
    assert!(asset.legacy_uv_correction);
    let mut preview_document = read_model_document(&mut container, &asset).unwrap();
    assert!(resolve_model_uv_origin(&mut container, &asset, &mut preview_document).unwrap());
    assert!(!preview_document.flip_v(false));
    let mut current=document;current.uv_origin_top_left=true;
    let mut current_asset=asset.clone();current_asset.document_hash=container.put_blob(&rmp_serde::to_vec_named(&current).unwrap(),"application/vnd.mtrpack.model+msgpack").unwrap();
    enrich_model_asset(&mut container, &mut current_asset, &current).unwrap();
    assert!(!current_asset.legacy_uv_correction);
    drop(container);fs::remove_dir_all(root).unwrap();
}

#[test]
fn pbr_import_bindings_and_images_survive_reopen_and_glb_conversion() {
    use crate::material::{AlphaMode, MaterialProperties, TextureChannel};
    let root=std::env::temp_dir().join(format!("mtr-pbr-{}",Uuid::new_v4()));fs::create_dir_all(&root).unwrap();
    let png=|pixel| {let mut out=std::io::Cursor::new(Vec::new());image::RgbaImage::from_pixel(2,2,image::Rgba(pixel)).write_to(&mut out,image::ImageFormat::Png).unwrap();out.into_inner()};
    for (name,pixel) in [("base",[255,255,255,128]),("normal",[128,128,255,255]),("metal",[64,0,0,255]),("rough",[192,0,0,255]),("emission",[255,64,0,255]),("ao",[128,128,128,255])] {fs::write(root.join(format!("{name}.png")),png(pixel)).unwrap();}
    fs::write(root.join("body.mtl"),"newmtl paint\nKd 1 1 1\nd 0.6\nPm 0.8\nPr 0.3\nKe 0.2 0.1 0\nmap_Kd base.png\nnorm normal.png\nmap_Pm metal.png\nmap_Pr rough.png\nmap_Ke emission.png\nmap_AO ao.png\n").unwrap();
    let source=root.join("body.obj");fs::write(&source,"mtllib body.mtl\no shell\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl paint\nf 1/1 2/2 3/3\n").unwrap();
    let path=root.join("pbr.mtrpack");let mut container=Container::create(&path,"PBR").unwrap();let train=TrainDefinition::new("Train","train");
    container.index.content.push(ContentEntry{id:train.id.clone(),kind:"train".into(),name:train.name.clone(),file:"train.json".into(),updated_at:0,resources:vec![]});write_document(&mut container,0,&train).unwrap();container.commit().unwrap();
    let imported=import_model_into(&mut container, TrainModelTarget { train_id: &train.id, carriage_id: &train.carriages[0].id, slot: "body", replace_layer_id: None },source.to_str().unwrap(),&BTreeMap::new(),Some(train.revision)).unwrap();
    let original=asset_preview(&mut container,&imported.asset,&[]).unwrap();let json=glb_json(&original);let material=&json["materials"][0];
    assert_eq!(material["alphaMode"],"BLEND");assert!((material["pbrMetallicRoughness"]["roughnessFactor"].as_f64().unwrap()-0.3).abs()<1e-6);
    for key in ["normalTexture","emissiveTexture","occlusionTexture"] {assert!(material[key]["index"].is_number());}
    let texture=material["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"].as_u64().unwrap() as usize;
    let image=json["textures"][texture]["source"].as_u64().unwrap() as usize;let view=json["images"][image]["bufferView"].as_u64().unwrap() as usize;
    let offset=json["bufferViews"][view]["byteOffset"].as_u64().unwrap() as usize;let length=json["bufferViews"][view]["byteLength"].as_u64().unwrap() as usize;
    let binary=28+u32::from_le_bytes(original[12..16].try_into().unwrap()) as usize;
    let packed=image::load_from_memory(&original[binary+offset..binary+offset+length]).unwrap().to_rgba8();assert_eq!(packed.get_pixel(0,0).0,[255,192,64,255]);
    assert_eq!(json["samplers"][0]["minFilter"],9987);
    let replacement=container.put_blob(&png([0,128,255,255]),"image/png").unwrap();
    let binding=MaterialBinding{material_id:"material-0".into(),texture_asset_id:None,properties:MaterialProperties{metalness:Some(1.0),roughness:Some(0.12),opacity:Some(0.4),alpha_mode:Some(AlphaMode::Blend),normal_scale:Some(0.5),maps:BTreeMap::from([(TextureChannel::Normal,replacement.clone())]),..Default::default()}};
    let mut train=imported.train;train.carriages[0].body_models[0].material_bindings=vec![binding.clone()];write_document(&mut container,0,&train).unwrap();container.commit().unwrap();drop(container);
    let mut reopened=Container::open(&path).unwrap();let restored=read_document::<TrainDefinition>(&mut reopened,0).unwrap();assert_eq!(restored,train);assert!(reopened.read_blob(&replacement).is_ok());
    let preview=asset_preview(&mut reopened,&imported.asset,&[binding]).unwrap();let edited=glb_json(&preview);assert_eq!(edited["materials"][0]["normalTexture"]["scale"],0.5);assert_eq!(edited["materials"][0]["pbrMetallicRoughness"]["metallicFactor"],1.0);
    assert_eq!(asset_preview(&mut reopened,&imported.asset,&[]).unwrap(),original);
    let lab_spec=reopened.put_blob(&png([80,231,200,254]),"image/png").unwrap();
    let lab_normal=reopened.put_blob(&png([100,140,160,42]),"image/png").unwrap();
    let mut train=restored;
    let properties=&mut train.carriages[0].body_models[0].material_bindings[0].properties;
    properties.lab_reflectance=Some(166);
    properties.maps=BTreeMap::from([(TextureChannel::LabNormal,lab_normal.clone()),(TextureChannel::LabSpecular,lab_spec.clone())]);
    write_document(&mut reopened,0,&train).unwrap();reopened.commit().unwrap();drop(reopened);
    let mut reopened=Container::open(&path).unwrap();let restored=read_document::<TrainDefinition>(&mut reopened,0).unwrap();assert_eq!(restored,train);
    assert!(reopened.read_blob(&lab_spec).is_ok()&&reopened.read_blob(&lab_normal).is_ok());
    let preview=asset_preview(&mut reopened,&imported.asset,&restored.carriages[0].body_models[0].material_bindings).unwrap();let json=glb_json(&preview);let m=&json["materials"][0];
    assert_eq!(m["extras"]["labNormal"],true);
    assert_eq!(m["extras"]["labSpecular"],true);
    assert_eq!(m["normalTexture"]["scale"],1.0);
    assert_eq!(m["pbrMetallicRoughness"]["metallicFactor"],1.0);assert_eq!(m["pbrMetallicRoughness"]["roughnessFactor"],1.0);
    assert!(m["extensions"]["KHR_materials_specular"]["specularColorTexture"]["index"].is_number());

    let mut normal_only=restored.carriages[0].body_models[0].material_bindings.clone();
    normal_only[0].properties.maps.remove(&TextureChannel::LabSpecular);
    let json=glb_json(&asset_preview(&mut reopened,&imported.asset,&normal_only).unwrap());
    let m=&json["materials"][0];
    assert_eq!(m["extras"]["labNormal"],true);
    assert!(m["extras"]["labSpecular"].is_null());
    assert_eq!(m["pbrMetallicRoughness"]["metallicFactor"],0.0);
    assert!((m["pbrMetallicRoughness"]["roughnessFactor"].as_f64().unwrap()-0.12).abs()<1e-6);
    let ior=m["extensions"]["KHR_materials_ior"]["ior"].as_f64().unwrap();
    let specular=m["extensions"]["KHR_materials_specular"]["specularColorFactor"][0].as_f64().unwrap();
    assert!((specular*((ior-1.0)/(ior+1.0)).powi(2)-166.0/255.0).abs()<1e-6);
    drop(reopened);fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_materials_have_defaults_and_invalid_edits_are_rejected() {
    let material:model::ModelMaterial=serde_json::from_value(serde_json::json!({"id":"m","name":"Paint","color":[1,1,1,1],"texture":null})).unwrap();
    assert_eq!(material.properties,crate::material::MaterialProperties::default());
    let binding:MaterialBinding=serde_json::from_value(serde_json::json!({"materialId":"m","textureAssetId":"hash"})).unwrap();assert!(binding.properties.maps.is_empty());
    assert!(crate::material::MaterialProperties{roughness:Some(f32::NAN),..Default::default()}.validate().is_err());
    assert!(crate::material::MaterialProperties{opacity:Some(2.0),..Default::default()}.validate().is_err());
}

#[test]
fn textured_import_reopens_and_replacement_is_independent() {
    let root = std::env::temp_dir().join(format!("mtr-workflow-{}", Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let path = root.join("workflow.mtrpack");
    let mut container = Container::create(&path, "Workflow").unwrap();
    let train = TrainDefinition::new("Train", "train");
    container.index.content.push(ContentEntry { id: train.id.clone(), kind: "train".into(), name: train.name.clone(), file: "train.json".into(), updated_at: 0, resources: vec![] });
    write_document(&mut container, 0, &train).unwrap(); container.commit().unwrap();
    let mut image_bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255])).write_to(&mut image_bytes, image::ImageFormat::Png).unwrap();
    fs::write(root.join("paint.png"), image_bytes.into_inner()).unwrap();
    fs::write(root.join("body.mtl"), "newmtl paint\nKd 1 1 1\nmap_Kd paint.png\n").unwrap();
    let model = root.join("body.obj");
    fs::write(&model, "mtllib body.mtl\no shell\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl paint\nf 1/1 2/2 3/3\n").unwrap();
    let imported = import_model_into(&mut container, TrainModelTarget { train_id: &train.id, carriage_id: &train.carriages[0].id, slot: "body", replace_layer_id: None }, model.to_str().unwrap(), &BTreeMap::new(), Some(train.revision)).unwrap();
    let asset = imported.asset;
    let preview = container.read_blob(&asset.preview_hash).unwrap();
    let glb = glb_json(&preview);
    assert_eq!(glb["images"][0]["mimeType"], "image/png");
    assert_eq!(glb["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["index"], 0);
    let mut image_bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(2,2,image::Rgb([0,255,0])).write_to(&mut image_bytes,image::ImageFormat::Jpeg).unwrap();
    let png = normalize_png(&image_bytes.into_inner()).unwrap(); assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let hash = container.put_blob(&png,"image/png").unwrap();
    let bindings = vec![MaterialBinding { material_id:"material-0".into(), texture_asset_id:Some(hash.clone()), properties: Default::default() }];
    assert_ne!(asset_preview(&mut container,&asset,&bindings).unwrap(),preview);
    assert_eq!(asset_preview(&mut container,&asset,&[]).unwrap(),preview);
    let mut train = imported.train; train.carriages[0].body_models[0].material_bindings = bindings;
    container.index.cover_hash = Some(hash.clone()); train.carriages[0].thumbnail_hash = Some(hash.clone());
    train.carriages[0].thumbnail_model_signature = Some("studio-thumbnail-v2".into());
    write_document(&mut container,0,&train).unwrap(); container.commit().unwrap(); drop(container);
    let mut reopened = Container::open(&path).unwrap();
    let restored = read_document::<TrainDefinition>(&mut reopened,0).unwrap(); assert_eq!(restored,train);
    assert_eq!(reopened.index.cover_hash.as_deref(),Some(hash.as_str()));
    assert_eq!(reopened.read_blob(&hash).unwrap(),png);
    // Missing dependencies and invalid slots must not mutate the active index.
    fs::remove_file(root.join("paint.png")).unwrap();
    let before = serde_json::to_value(&reopened.index).unwrap();
    assert!(import_model_into(&mut reopened, TrainModelTarget { train_id: &train.id, carriage_id: &train.carriages[0].id, slot: "body", replace_layer_id: None },model.to_str().unwrap(),&BTreeMap::new(),Some(train.revision)).is_err());
    assert_eq!(serde_json::to_value(&reopened.index).unwrap(),before);
    drop(reopened); fs::remove_dir_all(root).unwrap();
}

#[test]
fn binary_and_ascii_fbx_have_valid_static_geometry() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ufbx");
    for name in ["blender_279_default_6100_ascii.fbx", "blender_279_default_7400_binary.fbx"] {
        let path = fixtures.join(name);
        let (document, references, embedded) = model::parse_with_dependencies(&path,&BTreeMap::new()).unwrap();
        assert!(!document.parts.is_empty());
        assert!(document.parts.iter().all(|part| !part.indices.is_empty() && part.normals.len()==part.positions.len()));
        model::validate_document(&document).unwrap();
        assert_eq!(references,model::referenced_files(&path,&BTreeMap::new()).unwrap());
        assert!(embedded.iter().all(|(name,bytes)| !name.is_empty() && !bytes.is_empty()));
    }
}

#[test]
fn mqo_preserves_face_materials_and_uv_seams_and_rejects_bad_indices() {
    let root=std::env::temp_dir().join(format!("mtr-mqo-{}",Uuid::new_v4())); fs::create_dir_all(&root).unwrap();
    let path=root.join("faces.mqo");
    let source="Metasequoia Document\nFormat Text Ver 1.0\nMaterial 2 {\n\"red\" col(1 0 0 1)\n\"green\" col(0 1 0 1)\n}\nObject \"shell\" {\nvertex 4 {\n0 0 0\n100 0 0\n100 100 0\n0 100 0\n}\nface 2 {\n3 V(0 1 2) M(0) UV(0 0 1 0 1 1)\n3 V(0 2 3) M(1) UV(0.5 0.5 1 1 0 1)\n}\n}\nEof\n";
    fs::write(&path,source).unwrap(); let doc=model::parse(&path,&BTreeMap::new()).unwrap();
    assert_eq!(doc.parts.len(),2); assert_eq!(doc.parts[0].positions.len(),3); assert_eq!(doc.parts[1].texcoords[0],[0.5,0.5]);
    assert_eq!(doc.parts[0].positions[2],[-1.0,0.0,0.0]);
    fs::write(&path,source.replace("V(0 2 3)","V(0 2 99)")).unwrap(); assert!(model::parse(&path,&BTreeMap::new()).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn authored_train_round_trips_and_exports_all_three_formats() {
    let manifest=Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixtures=manifest.join("tests/fixtures/studio-train");
    let directory=std::env::temp_dir().join(format!("mtr-acceptance-{}",Uuid::new_v4()));
    fs::create_dir_all(&directory).unwrap();
    let source=directory.join("studio-train.mtrpack");
    let mut container=Container::create(&source,"Studio Acceptance").unwrap();
    let mut train=TrainDefinition::new("Studio Metro","studio_metro");train.mtr3_base_train_type="sp1900".into();
    container.index.content.push(ContentEntry{id:train.id.clone(),kind:"train".into(),name:train.name.clone(),file:"train.json".into(),updated_at:0,resources:vec![]});
    write_document(&mut container,0,&train).unwrap();container.commit().unwrap();
    for (slot,file) in [("body","body.obj"),("bogie1","bogie.obj"),("bogie2","bogie.obj")] {
        train=import_model_into(&mut container, TrainModelTarget { train_id: &train.id, carriage_id: &train.carriages[0].id, slot: slot, replace_layer_id: None },fixtures.join(file).to_str().unwrap(),&BTreeMap::new(),Some(train.revision)).unwrap().train;
    }
    let bogie_one=read_asset(&mut container,&train.carriages[0].bogie_1_models[0].asset_id).unwrap();
    let bogie_two=read_asset(&mut container,&train.carriages[0].bogie_2_models[0].asset_id).unwrap();
    assert_eq!(bogie_one.source_hash,bogie_two.source_hash);
    assert_eq!(bogie_one.document_hash,bogie_two.document_hash);
    let car_id=train.carriages[0].id.clone();
    train.preview_consist=vec![domain::PreviewCarriage{carriage_id:car_id.clone(),reversed:false},domain::PreviewCarriage{carriage_id:car_id.clone(),reversed:false},domain::PreviewCarriage{carriage_id:car_id,reversed:true}];
    write_document(&mut container,0,&train).unwrap();container.commit().unwrap();drop(container);
    let moved=directory.join("moved.mtrpack");fs::rename(&source,&moved).unwrap();
    let mut container=Container::open(&moved).unwrap();assert_eq!(read_document::<TrainDefinition>(&mut container,0).unwrap(),train);
    let body=read_asset(&mut container,&train.carriages[0].body_models[0].asset_id).unwrap();
    let preview=asset_preview(&mut container,&body,&[]).unwrap();assert_eq!(glb_json(&preview)["images"].as_array().unwrap().len(),2);
    for (name,target,version,format) in [("mtr4-obj","mtr4","1.20.4","obj"),("mtr4-mqo","mtr4","1.20.4","mqo"),("mtr3-nte","mtr3_nte","1.20.1","obj")] {
        let report=exporter::export(&mut container,&directory.join(format!("{name}.zip")),&ExportOptions{target:target.into(),minecraft_version:version.into(),model_format:format.into(),only_visible:false,mtr4_mesh_regions:false,bbmodel_format:String::new()}).unwrap();
        assert!(report.file_count>8);
    }
    // Keep reviewable native artifacts outside the source tree for desktop/game acceptance.
    let output=manifest.join("target/acceptance");fs::create_dir_all(&output).unwrap();
    drop(container);
    fs::copy(&moved,output.join("Studio Acceptance.mtrpack")).unwrap();
    for name in ["mtr4-obj","mtr4-mqo","mtr3-nte"] {fs::copy(directory.join(format!("{name}.zip")),output.join(format!("{name}.zip"))).unwrap();}
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn asset_catalog_reports_shared_layers_and_textures_across_content_types() {
    let root = std::env::temp_dir().join(format!("mtr-shared-references-{}", Uuid::new_v4()));
    let mut container = Container::create(&root.join("shared.mtrpack"), "Shared").unwrap();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/studio-train/body.obj");
    let asset = import_model_asset_into(&mut container, &source, &BTreeMap::new()).unwrap();
    let texture = asset.dependencies.iter().find(|dependency| dependency.media_type == "image/png").unwrap();
    let mut layer = new_model_layer(&asset);
    layer.material_bindings.push(MaterialBinding {
        material_id: "material-0".into(),
        texture_asset_id: Some(texture.hash.clone()),
        properties: Default::default(),
    });

    let mut train = TrainDefinition::new("Train", "train");
    train.carriages[0].name = "First carriage".into();
    train.carriages[0].bogie_1_models.push(layer.clone());
    let mut rail = RailDefinition::new("Track", "track");
    rail.models.push(layer.clone());
    let mut eye_candy = EyeCandyDefinition::new("Bench", "bench");
    eye_candy.models.push(layer);
    commit_edit(&mut container, |container| {
        append_document(container, &train)?;
        append_document(container, &rail)?;
        append_document(container, &eye_candy)?;
        Ok(())
    }).unwrap();
    let rail_index = entry_index::<RailDefinition>(&container, &rail.id).unwrap();
    assert!(read_document::<EyeCandyDefinition>(&mut container, rail_index).is_err());
    assert!(write_document(&mut container, rail_index, &eye_candy).is_err());

    let expected = [
        format!("Train / First carriage / {}", asset.name),
        format!("Track / {}", asset.name),
        format!("Bench / {}", asset.name),
    ];
    let catalog = asset_catalog(&mut container).unwrap();
    assert_eq!(catalog.models[0].references, expected);
    let references = &catalog.textures.iter().find(|item| item.hash == texture.hash).unwrap().references;
    assert!(references.starts_with(&expected));
    drop(container);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rail_documents_preserve_revision_references_and_reopen() {
    let root=std::env::temp_dir().join(format!("mtr-rails-{}",Uuid::new_v4())); fs::create_dir_all(&root).unwrap();
    let path=root.join("rails.mtrpack"); let mut container=Container::create(&path,"Rails").unwrap();
    let entry=create_rail_into(&mut container,"Track","track").unwrap();
    let rail=read_document::<RailDefinition>(&mut container,0).unwrap(); assert_eq!(rail.repeat_interval,0.6);
    assert!(update_rail_into(&mut container,rail.clone(),0).unwrap_err().contains("changed"));
    let source=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../public/models/rail.obj");
    let imported=import_rail_model_into(&mut container,&entry.id,&source,&BTreeMap::new(),1).unwrap();
    assert_eq!(imported.rail.revision,2); assert!(!imported.asset.parts.is_empty());
    let catalog=asset_catalog(&mut container).unwrap(); assert_eq!(catalog.models[0].references.len(),1);
    let before=serde_json::to_vec(&container.index).unwrap();
    assert!(import_rail_model_into(&mut container,&entry.id,&source,&BTreeMap::new(),1).is_err());
    assert!(import_rail_model_into(&mut container,&entry.id,&root.join("missing.obj"),&BTreeMap::new(),2).is_err());
    assert_eq!(before,serde_json::to_vec(&container.index).unwrap());
    let mut invalid=imported.rail.clone(); invalid.models[0].asset_id="missing".into();
    assert!(update_rail_into(&mut container,invalid,2).is_err());
    let generation=container.index.generation;
    container.index.generation=u64::MAX; // Force commit failure after the document append.
    let before_failed_commit=serde_json::to_vec(&container.index).unwrap();
    assert!(update_rail_into(&mut container,imported.rail.clone(),2).is_err());
    assert_eq!(before_failed_commit,serde_json::to_vec(&container.index).unwrap());
    assert_eq!(read_document::<RailDefinition>(&mut container,0).unwrap(),imported.rail);
    container.index.generation=generation;
    container.compact().unwrap(); drop(container);
    let mut reopened=Container::open(&path).unwrap(); assert_eq!(read_document::<RailDefinition>(&mut reopened,0).unwrap(),imported.rail);
    assert!(!asset_preview(&mut reopened,&imported.asset,&[]).unwrap().is_empty());
    drop(reopened);fs::remove_dir_all(root).unwrap();
}

// Explicit developer utility: regenerate the browser fixture from the bundled model pipeline.
#[test]
#[ignore]
fn generate_default_rail_browser_fixture() {
    let path=std::env::temp_dir().join(format!("rail-fixture-{}.mtrpack",Uuid::new_v4()));
    let mut container=Container::create(&path,"Fixture").unwrap();
    let public=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../public");
    let mut asset=import_model_asset_into(&mut container,&public.join("models/rail.obj"),&BTreeMap::new()).unwrap();
    let bytes=asset_preview(&mut container,&asset,&[]).unwrap();
    asset.id="fixture-default-rail".into();
    fs::create_dir_all(public.join("fixtures")).unwrap();
    fs::write(public.join("fixtures/default-rail.glb"),bytes).unwrap();
    let document: model::ModelDocument = rmp_serde::from_slice(&container.read_blob(&asset.document_hash).unwrap()).unwrap();
    let mut metadata=serde_json::to_value(&asset).unwrap();
    metadata["materials"]=serde_json::to_value(&document.materials).unwrap();
    fs::write(public.join("fixtures/default-rail.json"),serde_json::to_vec_pretty(&metadata).unwrap()).unwrap();
    drop(container);fs::remove_file(path).unwrap();
}

#[test]
fn default_rail_browser_fixture_has_material_metadata() {
    let metadata: serde_json::Value=serde_json::from_str(include_str!("../../public/fixtures/default-rail.json")).unwrap();
    let materials: Vec<model::ModelMaterial>=serde_json::from_value(metadata["materials"].clone()).unwrap();
    assert!(!materials.is_empty());
    let glb=glb_json(include_bytes!("../../public/fixtures/default-rail.glb"));
    assert_eq!(materials.len(),glb["materials"].as_array().unwrap().len());
    assert!(materials.iter().any(|material|material.texture.is_some()));
}

#[test]
fn eye_candy_round_trips_with_revision_checks_references_and_atomic_failures() {
    let root=std::env::temp_dir().join(format!("mtr-eye-candy-{}",Uuid::new_v4()));fs::create_dir_all(&root).unwrap();
    let path=root.join("props.mtrpack");let mut container=Container::create(&path,"Props").unwrap();
    let entry=create_eye_candy_into(&mut container,"Bench","bench").unwrap();
    assert!(create_eye_candy_into(&mut container,"Other","bench").is_err());
    assert!(create_eye_candy_into(&mut container,"BENCH","other").is_err());
    let source=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/studio-train/body.obj");
    let imported=import_eye_candy_model_into(&mut container,&entry.id,&source,&BTreeMap::new(),1).unwrap();
    assert_eq!(imported.eye_candy.revision,2);assert!(!imported.asset.parts.is_empty());
    assert_eq!(asset_catalog(&mut container).unwrap().models[0].references.len(),1);
    let before=serde_json::to_vec(&container.index).unwrap();
    assert!(import_eye_candy_model_into(&mut container,&entry.id,&source,&BTreeMap::new(),1).is_err());
    assert!(import_eye_candy_model_into(&mut container,&entry.id,&root.join("missing.obj"),&BTreeMap::new(),2).is_err());assert_eq!(before,serde_json::to_vec(&container.index).unwrap());
    let mut edited=imported.eye_candy.clone();edited.description="Station furniture".into();edited.models[0].transform.translation=[1.0,2.0,3.0];
    let edited=update_eye_candy_into(&mut container,edited,2).unwrap();assert_eq!(edited.revision,3);
    assert!(update_eye_candy_into(&mut container,edited.clone(),2).is_err());
    let mut invalid=edited.clone();invalid.models[0].asset_id="missing".into();assert!(update_eye_candy_into(&mut container,invalid,3).is_err());
    let generation=container.index.generation;container.index.generation=u64::MAX;
    let before=serde_json::to_vec(&container.index).unwrap();assert!(update_eye_candy_into(&mut container,edited.clone(),3).is_err());assert_eq!(before,serde_json::to_vec(&container.index).unwrap());
    assert!(delete_eye_candy_from(&mut container,&entry.id).is_err());assert_eq!(before,serde_json::to_vec(&container.index).unwrap());container.index.generation=generation;
    container.compact().unwrap();drop(container);let mut reopened=Container::open(&path).unwrap();
    assert_eq!(read_document::<EyeCandyDefinition>(&mut reopened,0).unwrap(),edited);assert!(!asset_preview(&mut reopened,&imported.asset,&[]).unwrap().is_empty());
    delete_eye_candy_from(&mut reopened,&entry.id).unwrap();assert!(reopened.index.content.is_empty());assert!(asset_catalog(&mut reopened).unwrap().models[0].references.is_empty());
    drop(reopened);fs::remove_dir_all(root).unwrap();
}

#[test]
fn eye_candy_replaces_one_model_and_rejects_multi_model_updates_atomically() {
    let root = std::env::temp_dir().join(format!("mtr-eye-candy-replace-{}", Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let path = root.join("props.mtrpack");
    let mut container = Container::create(&path, "Props").unwrap();
    let entry = create_eye_candy_into(&mut container, "Bench", "bench").unwrap();
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/studio-train");
    let first = import_eye_candy_model_into(&mut container, &entry.id, &fixtures.join("body.obj"), &BTreeMap::new(), 1).unwrap();
    let mut edited = first.eye_candy;
    edited.models[0].transform = domain::ModelTransform { translation: [1.0, 2.0, 3.0], rotation: [0.0, 0.5, 0.0], scale: [2.0; 3] };
    let edited = update_eye_candy_into(&mut container, edited, 2).unwrap();

    let before = serde_json::to_vec(&container.index).unwrap();
    let mut invalid = edited.clone();
    invalid.models.push(invalid.models[0].clone());
    assert!(update_eye_candy_into(&mut container, invalid, 3).unwrap_err().contains("only one model"));
    assert_eq!(before, serde_json::to_vec(&container.index).unwrap());
    let generation = container.index.generation;
    container.index.generation = u64::MAX;
    let before = serde_json::to_vec(&container.index).unwrap();
    assert!(import_eye_candy_model_into(&mut container, &entry.id, &fixtures.join("bogie.obj"), &BTreeMap::new(), 3).is_err());
    assert_eq!(before, serde_json::to_vec(&container.index).unwrap());
    assert_eq!(read_document::<EyeCandyDefinition>(&mut container, 0).unwrap(), edited);
    container.index.generation = generation;

    // Legacy files may still be read, but their next explicit import replaces all layers.
    let mut legacy = edited.clone();
    let mut extra = legacy.models[0].clone();
    extra.id = Uuid::new_v4().to_string();
    legacy.models.push(extra);
    write_document(&mut container, 0, &legacy).unwrap();
    container.commit().unwrap();
    let replacement = import_eye_candy_model_into(&mut container, &entry.id, &fixtures.join("bogie.obj"), &BTreeMap::new(), 3).unwrap();
    assert_eq!(replacement.eye_candy.models.len(), 1);
    assert_eq!(replacement.eye_candy.revision, 4);
    let layer = &replacement.eye_candy.models[0];
    assert_eq!(layer.id, edited.models[0].id);
    assert_eq!(layer.transform, edited.models[0].transform);
    assert_eq!(layer.asset_id, replacement.asset.id);
    assert_ne!(layer.asset_id, first.asset.id);
    let catalog = asset_catalog(&mut container).unwrap();
    assert!(catalog.models.iter().find(|asset| asset.id == first.asset.id).unwrap().references.is_empty());
    assert_eq!(catalog.models.iter().find(|asset| asset.id == replacement.asset.id).unwrap().references.len(), 1);
    container.compact().unwrap();
    drop(container);
    let mut reopened = Container::open(&path).unwrap();
    assert_eq!(read_document::<EyeCandyDefinition>(&mut reopened, 0).unwrap(), replacement.eye_candy);
    drop(reopened);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn blockbench_train_import_reopens_and_exports_with_eye_candy_in_both_targets() {
    let root=std::env::temp_dir().join(format!("bbmodel-workflow-{}",Uuid::new_v4()));fs::create_dir_all(&root).unwrap();
    let path=root.join("acceptance.mtrpack");let mut container=Container::create(&path,"BBMODEL and Eye Candy Acceptance").unwrap();
    let mut train=TrainDefinition::new("Blockbench Train","blockbench_train");train.mtr3_base_train_type="sp1900".into();
    let id=train.id.clone();let car=train.carriages[0].id.clone();
    container.index.content.push(ContentEntry {id:id.clone(),kind:"train".into(),name:train.name.clone(),file:format!("content/trains/{id}.json"),updated_at:0,resources:vec![]});write_document(&mut container,0,&train).unwrap();container.commit().unwrap();
    let source=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mtr4-4.0.5/bogie_1.bbmodel");
    let result=import_model_into(&mut container, TrainModelTarget { train_id: &id, carriage_id: &car, slot: "body", replace_layer_id: None },&source.to_string_lossy(),&BTreeMap::new(),Some(1)).unwrap();
    assert_eq!(result.asset.source_format,domain::ModelFormat::Bbmodel);assert_eq!(container.read_blob(&result.asset.source_hash).unwrap(),fs::read(&source).unwrap());
    assert_eq!(glb_json(&asset_preview(&mut container,&result.asset,&[]).unwrap())["images"].as_array().unwrap().len(),1);
    import_model_into(&mut container, TrainModelTarget { train_id: &id, carriage_id: &car, slot: "bogie1", replace_layer_id: None },&source.to_string_lossy(),&BTreeMap::new(),Some(2)).unwrap();
    let result=import_model_into(&mut container, TrainModelTarget { train_id: &id, carriage_id: &car, slot: "bogie2", replace_layer_id: None },&source.to_string_lossy(),&BTreeMap::new(),Some(3)).unwrap();train=result.train;
    assert_eq!(asset_catalog(&mut container).unwrap().models[0].references.len(),3);
    let entry=create_eye_candy_into(&mut container,"Station Prop","station_prop").unwrap();
    let prop_source=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/studio-train/body.obj");
    let imported=import_eye_candy_model_into(&mut container,&entry.id,&prop_source,&BTreeMap::new(),1).unwrap();let mut prop=imported.eye_candy;prop.models[0].transform.scale=[0.25;3];
    let prop=update_eye_candy_into(&mut container,prop,2).unwrap();container.compact().unwrap();drop(container);
    let mut container=Container::open(&path).unwrap();assert_eq!(read_document::<TrainDefinition>(&mut container,0).unwrap(),train);assert_eq!(read_document::<EyeCandyDefinition>(&mut container,1).unwrap(),prop);
    let acceptance=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/acceptance");fs::create_dir_all(&acceptance).unwrap();
    for target in ["mtr4","mtr3_nte"] {for choice in ["bbmodel","obj"] {
        let options=ExportOptions {target:target.into(),minecraft_version:if target=="mtr4"{"1.20.4"}else{"1.20.1"}.into(),model_format:"obj".into(),only_visible:false,mtr4_mesh_regions:false,bbmodel_format:choice.into()};
        assert!(exporter::validate(&mut container,&options).unwrap().is_empty());
        exporter::export(&mut container,&acceptance.join(format!("bbmodel-{target}-{choice}.zip")),&options).unwrap();
    }}
    drop(container);fs::copy(&path,acceptance.join("BBMODEL and Eye Candy Acceptance.mtrpack")).unwrap();fs::remove_dir_all(root).unwrap();
}
