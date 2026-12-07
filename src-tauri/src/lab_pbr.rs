//! LabPBR 1.3 data textures. UI/glTF roughness is perceptual; GGX squares it.
//! Therefore Lab perceptual smoothness is 1 - UI roughness (not 1 - sqrt(UI roughness)).
use crate::material::{MaterialProperties, TextureChannel as C};
use std::collections::BTreeMap;

pub fn png(image: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(bytes.into_inner())
}
pub fn decode(bytes: &[u8]) -> Result<image::RgbaImage, String> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map(|i| i.to_rgba8())
        .map_err(|e| format!("Cannot decode PBR texture: {e}"))
}
pub const MAX_DIELECTRIC: u8 = 229;
pub const DEFAULT_F0: u8 = 10;
pub const PREVIEW_IOR: f32 = 100.0;
const PREVIEW_IOR_F0: f32 = ((PREVIEW_IOR - 1.0) / (PREVIEW_IOR + 1.0))
    * ((PREVIEW_IOR - 1.0) / (PREVIEW_IOR + 1.0));

pub fn has_pbr(p: &MaterialProperties) -> bool {
    p.lab_reflectance.is_some()
        || p.metalness.is_some()
        || p.roughness.is_some()
        || p.emissive.is_some()
        || !p.maps.is_empty()
}

/// Export imported Lab channels unchanged; otherwise bake conventional maps and factors.
/// Conventional metalness needs an approximation when no Lab reflectance is authored.
pub fn encode(
    p: &MaterialProperties,
    maps: &BTreeMap<C, Vec<u8>>,
    size: (u32, u32),
) -> Result<Option<[Vec<u8>; 2]>, String> {
    p.validate()?;
    if !has_pbr(p) {
        return Ok(None);
    }
    let maps = maps
        .iter()
        .map(|(c, b)| {
            Ok((
                *c,
                image::imageops::resize(
                    &decode(b)?,
                    size.0,
                    size.1,
                    image::imageops::FilterType::Nearest,
                ),
            ))
        })
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    let sample = |c, x, y, default| maps.get(&c).map_or(default, |i| i.get_pixel(x, y).0);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let normal = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        if let Some(i) = maps.get(&C::LabNormal) {
            return *i.get_pixel(x, y);
        }
        if !maps.contains_key(&C::Normal) {
            return image::Rgba([128, 128, sample(C::Occlusion, x, y, [255; 4])[0], 255]);
        }
        let n = sample(C::Normal, x, y, [128, 128, 255, 255]);
        let strength = p.normal_scale.unwrap_or(1.0);
        let nx = (n[0] as f32 / 255.0 * 2.0 - 1.0) * strength;
        let ny = (n[1] as f32 / 255.0 * 2.0 - 1.0) * strength;
        let length = (nx * nx + ny * ny).sqrt().max(1.0);
        image::Rgba([
            byte(nx / length * 0.5 + 0.5),
            byte(-ny / length * 0.5 + 0.5),
            sample(C::Occlusion, x, y, [255; 4])[0],
            255,
        ])
    });
    let spec = image::RgbaImage::from_fn(size.0, size.1, |x, y| {
        if let Some(i) = maps.get(&C::LabSpecular) {
            return *i.get_pixel(x, y);
        }
        let rough =
            sample(C::Roughness, x, y, [255; 4])[0] as f32 / 255.0 * p.roughness.unwrap_or(0.8);
        let metal =
            sample(C::Metalness, x, y, [255; 4])[0] as f32 / 255.0 * p.metalness.unwrap_or(0.0);
        let emission = p.emissive.unwrap_or([0.0; 3]);
        let emap = sample(C::Emissive, x, y, [255; 4]);
        let e = (0..3)
            .map(|i| emission[i] * srgb_to_linear(emap[i] as f32 / 255.0))
            .fold(0.0_f32, f32::max);
        image::Rgba([
            byte(1.0 - rough),
            p.lab_reflectance
                .unwrap_or(if metal >= 0.5 { 255 } else { DEFAULT_F0 }),
            0,
            (e.clamp(0.0, 1.0) * 254.0).round() as u8,
        ])
    });
    Ok(Some([png(&normal)?, png(&spec)?]))
}

pub struct Preview {
    pub normal: Option<Vec<u8>>,
    pub ao: Option<Vec<u8>>,
    pub rough_metal: Option<Vec<u8>>,
    pub reflectance: Option<Vec<u8>>,
}
/// Decode Lab data to OpenGL normals, linear AO, glTF perceptual roughness/metalness,
/// and KHR_materials_specular dielectric F0.
pub fn preview(normal: Option<&Vec<u8>>, spec: Option<&image::RgbaImage>) -> Result<Preview, String> {
    let mut result = Preview {
        normal: None,
        ao: None,
        rough_metal: None,
        reflectance: None,
    };
    if let Some(bytes) = normal {
        let source = decode(bytes)?;
        let n = image::RgbaImage::from_fn(source.width(), source.height(), |x, y| {
            let p = source.get_pixel(x, y);
            let nx = p[0] as f32 / 255.0 * 2.0 - 1.0;
            let ny = p[1] as f32 / 255.0 * 2.0 - 1.0;
            image::Rgba([
                p[0],
                255 - p[1],
                (((1.0 - nx * nx - ny * ny).max(0.0).sqrt() * 0.5 + 0.5) * 255.0).round() as u8,
                255,
            ])
        });
        result.normal = Some(png(&n)?);
        result.ao = Some(png(&image::RgbaImage::from_fn(
            source.width(),
            source.height(),
            |x, y| {
                let a = source.get_pixel(x, y)[2];
                image::Rgba([a, a, a, 255])
            },
        ))?);
    }
    if let Some(source) = spec {
        let map = |f: fn([u8; 4]) -> [u8; 4]| {
            png(&image::RgbaImage::from_fn(
                source.width(),
                source.height(),
                |x, y| image::Rgba(f(source.get_pixel(x, y).0)),
            ))
        };
        result.rough_metal = Some(map(|p| {
            [255, 255 - p[0], if p[1] > MAX_DIELECTRIC { 255 } else { 0 }, 255]
        })?);
        // Three's physical material multiplies dielectric F0 by specularColor.
        // IOR=100 gives a base F0 near 1; compensate it in the decoded texture.
        result.reflectance = Some(map(|p| {
            let f = if p[1] <= MAX_DIELECTRIC {
                specular_factor(p[1])
            } else {
                1.0
            };
            let s = (linear_to_srgb(f) * 255.0).round() as u8;
            [s, s, s, 255]
        })?);
    }
    Ok(result)
}

pub fn specular_factor(green: u8) -> f32 {
    green as f32 / 255.0 / PREVIEW_IOR_F0
}

pub fn emission_texture(
    base: Option<&image::RgbaImage>,
    spec: &image::RgbaImage,
) -> Result<Option<Vec<u8>>, String> {
    if !spec.pixels().any(|p| (1..=254).contains(&p[3])) {
        return Ok(None);
    }
    let (width, height) = combined_size(base, spec)?;
    let image = image::RgbaImage::from_fn(width, height, |x, y| {
        let strength = sample(spec, x, y, width, height)[3];
        let strength = if strength == 255 { 0.0 } else { strength as f32 / 254.0 };
        let albedo = base.map_or([255; 4], |i| sample(i, x, y, width, height));
        let [r, g, b, _] = albedo.map(|v| encode_scaled_color(v, strength));
        image::Rgba([r, g, b, 255])
    });
    Ok(Some(png(&image)?))
}
// Predefined conductor F0 at normal incidence, computed from Lab's published n/k.
// Lab albedo tints these reflections. glTF expresses the result as metallic base color.
pub fn conductor_base(
    base: Option<&image::RgbaImage>,
    spec: &image::RgbaImage,
) -> Result<Option<Vec<u8>>, String> {
    if !spec.pixels().any(|p| (230..=237).contains(&p[1])) {
        return Ok(None);
    }
    let (width, height) = combined_size(base, spec)?;
    let tints: [_; 8] = std::array::from_fn(|index| conductor_f0(230 + index as u8).unwrap());
    let image = image::RgbaImage::from_fn(width, height, |x, y| {
        let mut pixel = base.map_or([255; 4], |i| sample(i, x, y, width, height));
        let green = sample(spec, x, y, width, height)[1];
        if let Some(f0) = green.checked_sub(230).and_then(|index| tints.get(index as usize)) {
            for c in 0..3 {
                pixel[c] = encode_scaled_color(pixel[c], f0[c]);
            }
        }
        image::Rgba(pixel)
    });
    Ok(Some(png(&image)?))
}

pub fn conductor_f0(code: u8) -> Option<[f32; 3]> {
    let nk = [
        ([2.9114, 2.9497, 2.5845], [3.0893, 2.9318, 2.7670]),
        ([0.18299, 0.42108, 1.3734], [3.4242, 2.3459, 1.7704]),
        ([1.3456, 0.96521, 0.61722], [7.4746, 6.3995, 5.3031]),
        ([3.1071, 3.1812, 2.3230], [3.3314, 3.3291, 3.1350]),
        ([0.27105, 0.67693, 1.3164], [3.6092, 2.6248, 2.2921]),
        ([1.9100, 1.8300, 1.4400], [3.5100, 3.4000, 3.1800]),
        ([2.3757, 2.0847, 1.8453], [4.2655, 3.7153, 3.1365]),
        ([0.15943, 0.14512, 0.13547], [3.9291, 3.1900, 2.3808]),
    ];
    let &(n, k) = nk.get(code.checked_sub(230)? as usize)?;
    Some(std::array::from_fn(|c| {
        ((n[c] - 1.0_f32).powi(2) + k[c] * k[c]) / ((n[c] + 1.0).powi(2) + k[c] * k[c])
    }))
}

fn combined_size(base: Option<&image::RgbaImage>, spec: &image::RgbaImage) -> Result<(u32, u32), String> {
    let size = base.map_or(spec.dimensions(), |i| {
        (i.width().max(spec.width()), i.height().max(spec.height()))
    });
    if size.0 as u64 * size.1 as u64 * 4 > 256 * 1024 * 1024 {
        return Err("PBR texture dimensions exceed the image memory limit.".into());
    }
    Ok(size)
}

fn sample(image: &image::RgbaImage, x: u32, y: u32, width: u32, height: u32) -> [u8; 4] {
    image.get_pixel(x * image.width() / width, y * image.height() / height).0
}

pub fn encode_scaled_color(value: u8, scale: f32) -> u8 {
    (linear_to_srgb(srgb_to_linear(value as f32 / 255.0) * scale) * 255.0).round() as u8
}
pub fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}
pub fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pixel(p: [u8; 4]) -> Vec<u8> {
        png(&image::RgbaImage::from_pixel(1, 1, image::Rgba(p))).unwrap()
    }
    #[test]
    fn scalar_material_encodes_lab_defaults_and_perceptual_roughness() {
        let p = MaterialProperties {
            roughness: Some(0.25),
            metalness: Some(1.0),
            ..Default::default()
        };
        let [n, s] = encode(&p, &BTreeMap::new(), (2, 3)).unwrap().unwrap();
        assert_eq!(decode(&n).unwrap().get_pixel(0, 0).0, [128, 128, 255, 255]);
        assert_eq!(decode(&s).unwrap().get_pixel(0, 0).0, [191, 255, 0, 0]);
        assert_eq!(decode(&s).unwrap().dimensions(), (2, 3));
        assert!(
            encode(&MaterialProperties::default(), &BTreeMap::new(), (1, 1))
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn lab_channels_override_scalars_and_preserve_height_porosity_and_alpha() {
        let n = pixel([170, 100, 150, 42]);
        let s = pixel([77, 231, 200, 254]);
        let p = MaterialProperties {
            roughness: Some(1.0),
            maps: BTreeMap::from([(C::LabNormal, "n".into()), (C::LabSpecular, "s".into())]),
            ..Default::default()
        };
        let result = encode(
            &p,
            &BTreeMap::from([(C::LabNormal, n.clone()), (C::LabSpecular, s.clone())]),
            (1, 1),
        )
        .unwrap()
        .unwrap();
        assert_eq!(decode(&result[0]).unwrap(), decode(&n).unwrap());
        assert_eq!(decode(&result[1]).unwrap(), decode(&s).unwrap());
        let spec = decode(&s).unwrap();
        let decoded = preview(Some(&n), Some(&spec)).unwrap();
        assert_eq!(
            decode(&decoded.normal.unwrap()).unwrap().get_pixel(0, 0)[1],
            155
        );
        assert_eq!(
            decode(&decoded.ao.unwrap()).unwrap().get_pixel(0, 0)[0],
            150
        );
        assert_eq!(
            decode(&decoded.rough_metal.unwrap())
                .unwrap()
                .get_pixel(0, 0)
                .0,
            [255, 178, 255, 255]
        );
        assert_eq!(
            decode(&emission_texture(None, &spec).unwrap().unwrap()).unwrap().get_pixel(0, 0)[0],
            255
        );
        let spec = decode(&pixel([0, 10, 0, 255])).unwrap();
        assert!(emission_texture(None, &spec).unwrap().is_none());
    }

    #[test]
    fn authored_reflectance_overrides_metalness_without_crossing_the_conductor_boundary() {
        for green in [0, 166, MAX_DIELECTRIC, 230, 237, 255] {
            let p = MaterialProperties {
                lab_reflectance: Some(green),
                metalness: Some(0.89),
                ..Default::default()
            };
            let [_, s] = encode(&p, &BTreeMap::new(), (1, 1)).unwrap().unwrap();
            let s = decode(&s).unwrap();
            assert_eq!(s.get_pixel(0, 0)[1], green);
            let decoded = preview(None, Some(&s)).unwrap();
            let rough_metal = decode(&decoded.rough_metal.unwrap()).unwrap();
            assert_eq!(rough_metal.get_pixel(0, 0)[2], if green > MAX_DIELECTRIC { 255 } else { 0 });
            if green <= MAX_DIELECTRIC {
                let color = decode(&decoded.reflectance.unwrap()).unwrap().get_pixel(0, 0)[0];
                let f0 = srgb_to_linear(color as f32 / 255.0) * PREVIEW_IOR_F0;
                assert!((f0 - green as f32 / 255.0).abs() < 0.005);
            }
        }
        let p = MaterialProperties { lab_reflectance: Some(238), ..Default::default() };
        assert!(encode(&p, &BTreeMap::new(), (1, 1)).is_err());
    }

    #[test]
    fn emission_combines_linear_strength_with_full_resolution_srgb_albedo() {
        let base = image::RgbaImage::from_fn(4, 1, |x, _| image::Rgba([255, (x * 85) as u8, 0, 255]));
        let spec = image::RgbaImage::from_fn(2, 1, |x, _| image::Rgba([0, 10, 0, if x == 0 { 127 } else { 255 }]));
        let emission = decode(&emission_texture(Some(&base), &spec).unwrap().unwrap()).unwrap();
        assert_eq!(emission.dimensions(), base.dimensions());
        assert_eq!(emission.get_pixel(0, 0).0, [188, 0, 0, 255]);
        assert_eq!(emission.get_pixel(1, 0).0, [188, 60, 0, 255]);
        assert_eq!(emission.get_pixel(2, 0).0, [0, 0, 0, 255]);
    }

    #[test]
    fn lab_specular_leaves_conventional_normal_strength_intact() {
        let p = MaterialProperties {
            normal_scale: Some(0.5),
            maps: BTreeMap::from([(C::LabSpecular, "s".into()), (C::Normal, "n".into())]),
            ..Default::default()
        };
        let maps = BTreeMap::from([(C::Normal, pixel([191, 191, 255, 255])), (C::LabSpecular, pixel([12, 234, 77, 0]))]);
        let [n, s] = encode(&p, &maps, (2, 2)).unwrap().unwrap();
        assert_eq!(decode(&n).unwrap().get_pixel(1, 1).0, [159, 96, 255, 255]);
        assert_eq!(decode(&s).unwrap().get_pixel(1, 1).0, [12, 234, 77, 0]);
    }
    #[test]
    fn conductor_ids_produce_distinct_reflection_colors() {
        let gold = decode(
            &conductor_base(None, &decode(&pixel([0, 231, 0, 255])).unwrap())
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        let p = gold.get_pixel(0, 0);
        assert!(p[0] > p[1] && p[1] > p[2]);
        assert!(conductor_base(None, &decode(&pixel([0, 255, 0, 255])).unwrap())
            .unwrap()
            .is_none());
    }
}
