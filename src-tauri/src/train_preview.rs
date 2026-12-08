use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{domain::CarPlacementRule, placement::PlacementFilters};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LegacyCarriage {
    id: String,
    placement: CarPlacementRule,
    layers: Vec<LegacyLayer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyLayer {
    id: String,
    asset_id: String,
    part_rules: BTreeMap<String, CarPlacementRule>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LegacySlot<'a> {
    index: usize,
    z: f64,
    carriages: Vec<LegacyCarriageInstance<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LegacyCarriageInstance<'a> {
    id: &'a str,
    hidden_by_layer: BTreeMap<&'a str, Vec<&'a str>>,
}

pub(crate) fn arrange_legacy_slots<'a>(
    length: f64,
    count: u32,
    carriages: &'a [LegacyCarriage],
    asset_parts: &'a BTreeMap<String, Vec<String>>,
) -> Vec<LegacySlot<'a>> {
    let count = count.clamp(1, 64);
    let mut slots: Vec<_> = (0..count)
        .map(|index| LegacySlot {
            index: index as usize,
            z: (f64::from(count - 1) / 2.0 - f64::from(index)) * length,
            carriages: vec![],
        })
        .collect();
    for carriage in carriages {
        let default = PlacementFilters::preview(&carriage.placement);
        let mut occupies = vec![false; slots.len()];
        let mut hidden_by_slot = vec![BTreeMap::new(); slots.len()];
        let mut has_parts = false;
        for layer in &carriage.layers {
            let Some(parts) = asset_parts.get(&layer.asset_id) else {
                continue;
            };
            for part in parts {
                has_parts = true;
                let override_filters = layer.part_rules.get(part).map(PlacementFilters::preview);
                let filters = override_filters.as_ref().unwrap_or(&default);
                for (index, (occupied, hidden)) in
                    occupies.iter_mut().zip(&mut hidden_by_slot).enumerate()
                {
                    if filters.matches(index as i64 + 1, i64::from(count)) {
                        *occupied = true;
                    } else {
                        hidden
                            .entry(layer.id.as_str())
                            .or_insert_with(Vec::new)
                            .push(part.as_str());
                    }
                }
            }
        }
        for (slot, (occupied, hidden_by_layer)) in slots
            .iter_mut()
            .zip(occupies.into_iter().zip(hidden_by_slot))
        {
            if occupied || (!has_parts && default.matches(slot.index as i64 + 1, i64::from(count)))
            {
                slot.carriages.push(LegacyCarriageInstance {
                    id: &carriage.id,
                    hidden_by_layer,
                });
            }
        }
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::PlacementPreset;

    #[test]
    fn legacy_slots_share_export_syntax_and_keep_overrides_and_empty_slots() {
        let all_but_first = CarPlacementRule {
            preset: PlacementPreset::Custom,
            blacklist: "+1".into(),
            ..Default::default()
        };
        assert_eq!(all_but_first.expressions().unwrap().1, "1");
        let carriages = [
            LegacyCarriage {
                id: "car".into(),
                placement: all_but_first,
                layers: vec![LegacyLayer {
                    id: "body".into(),
                    asset_id: "asset".into(),
                    part_rules: BTreeMap::from([(
                        "cab".into(),
                        CarPlacementRule {
                            preset: PlacementPreset::Last,
                            ..Default::default()
                        },
                    )]),
                }],
            },
            LegacyCarriage {
                id: "extra".into(),
                placement: CarPlacementRule {
                    preset: PlacementPreset::Last,
                    ..Default::default()
                },
                layers: vec![],
            },
        ];
        let assets = BTreeMap::from([("asset".into(), vec!["cab".into(), "body".into()])]);
        let slots = arrange_legacy_slots(20.0, 3, &carriages, &assets);
        assert_eq!(
            slots.iter().map(|slot| slot.z).collect::<Vec<_>>(),
            vec![20.0, 0.0, -20.0]
        );
        assert!(slots[0].carriages.is_empty());
        assert_eq!(slots[1].carriages[0].hidden_by_layer["body"], vec!["cab"]);
        assert!(slots[2].carriages[0].hidden_by_layer.is_empty());
        assert_eq!(slots[2].carriages[1].id, "extra");
    }
}
