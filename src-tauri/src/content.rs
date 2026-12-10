use crate::{
    container::{Container, ContentEntry},
    domain::{slugify, EyeCandyDefinition, RailDefinition, SignDefinition, TrainDefinition},
    now_ms,
};
use serde::{de::DeserializeOwned, Serialize};

pub(crate) trait ContentDocument: DeserializeOwned + Serialize {
    const KIND: &'static str;
    const LABEL: &'static str;
    const DIRECTORY: &'static str;
    const NEW_MEDIA_TYPE: Option<&'static str> = None;

    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn revision(&self) -> u64;

    fn recover_legacy(_bytes: &[u8], _entry: &ContentEntry) -> Option<serde_json::Result<Self>> {
        None
    }
}

impl ContentDocument for TrainDefinition {
    const KIND: &'static str = "train";
    const LABEL: &'static str = "Train";
    const DIRECTORY: &'static str = "trains";
    const NEW_MEDIA_TYPE: Option<&'static str> = Some("application/json");

    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn revision(&self) -> u64 {
        self.revision
    }

    fn recover_legacy(bytes: &[u8], entry: &ContentEntry) -> Option<serde_json::Result<Self>> {
        Some(
            serde_json::from_slice::<serde_json::Value>(bytes).map(|legacy| {
                let name = legacy
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or(&entry.name);
                let mut train = TrainDefinition::new(name, &slugify(name, "train"));
                train.id = entry.id.clone();
                train
            }),
        )
    }
}

impl ContentDocument for RailDefinition {
    const KIND: &'static str = "rail";
    const LABEL: &'static str = "Rail";
    const DIRECTORY: &'static str = "rails";

    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn revision(&self) -> u64 {
        self.revision
    }
}

impl ContentDocument for EyeCandyDefinition {
    const KIND: &'static str = "eye_candy";
    const LABEL: &'static str = "Eye candy";
    const DIRECTORY: &'static str = "eye_candy";

    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn revision(&self) -> u64 {
        self.revision
    }
}

impl ContentDocument for SignDefinition {
    const KIND: &'static str = "sign";
    const LABEL: &'static str = "Sign";
    const DIRECTORY: &'static str = "signs";

    fn id(&self) -> &str { &self.id }
    fn name(&self) -> &str { &self.name }
    fn revision(&self) -> u64 { self.revision }
}

fn missing_entry<D: ContentDocument>() -> String {
    format!(
        "The selected {} no longer exists.",
        D::LABEL.to_ascii_lowercase()
    )
}

pub(crate) fn entry_index<D: ContentDocument>(
    container: &Container,
    id: &str,
) -> Result<usize, String> {
    container
        .index
        .content
        .iter()
        .position(|entry| entry.kind == D::KIND && entry.id == id)
        .ok_or_else(missing_entry::<D>)
}

pub(crate) fn read_document<D: ContentDocument>(
    container: &mut Container,
    index: usize,
) -> Result<D, String> {
    let label = D::LABEL.to_ascii_lowercase();
    let entry = container
        .index
        .content
        .get(index)
        .filter(|entry| entry.kind == D::KIND)
        .cloned()
        .ok_or_else(missing_entry::<D>)?;
    let hash = entry
        .resources
        .first()
        .ok_or_else(|| format!("The {label} document is missing."))?;
    let bytes = container.read_blob(hash)?;
    serde_json::from_slice(&bytes)
        .or_else(|error| D::recover_legacy(&bytes, &entry).unwrap_or(Err(error)))
        .map_err(|error| format!("Invalid {label} document: {error}"))
}

pub(crate) fn load_for_export<D: ContentDocument>(
    container: &mut Container,
) -> Result<Vec<D>, String> {
    let entries: Vec<_> = container
        .index
        .content
        .iter()
        .filter(|entry| entry.kind == D::KIND)
        .cloned()
        .collect();
    entries
        .into_iter()
        .map(|entry| {
            let hash = entry
                .resources
                .first()
                .ok_or_else(|| format!("{} {} has no document.", D::LABEL, entry.name))?;
            let bytes = container.read_blob(hash)?;
            serde_json::from_slice(&bytes).map_err(|error| {
                format!(
                    "Invalid {} {}: {error}",
                    D::LABEL.to_ascii_lowercase(),
                    entry.name
                )
            })
        })
        .collect()
}

pub(crate) fn append_document<D: ContentDocument>(
    container: &mut Container,
    document: &D,
) -> Result<ContentEntry, String> {
    let media_type = format!("application/vnd.mtrpack.{}+json", D::KIND);
    let bytes = serde_json::to_vec(document).map_err(|error| error.to_string())?;
    let hash = container.put_blob(&bytes, D::NEW_MEDIA_TYPE.unwrap_or(&media_type))?;
    let entry = ContentEntry {
        id: document.id().to_string(),
        kind: D::KIND.to_string(),
        name: document.name().to_string(),
        file: format!("content/{}/{}.json", D::DIRECTORY, document.id()),
        updated_at: now_ms() as u128,
        resources: vec![hash],
    };
    container.index.content.push(entry.clone());
    Ok(entry)
}

pub(crate) fn write_document<D: ContentDocument>(
    container: &mut Container,
    index: usize,
    document: &D,
) -> Result<(), String> {
    if !container
        .index
        .content
        .get(index)
        .is_some_and(|entry| entry.kind == D::KIND && entry.id == document.id())
    {
        return Err(missing_entry::<D>());
    }
    let bytes = serde_json::to_vec(document).map_err(|error| error.to_string())?;
    let hash = container.put_blob(&bytes, &format!("application/vnd.mtrpack.{}+json", D::KIND))?;
    let entry = &mut container.index.content[index];
    entry.name = document.name().to_string();
    entry.updated_at = now_ms() as u128;
    entry.resources = vec![hash];
    Ok(())
}

pub(crate) fn commit_edit<T>(
    container: &mut Container,
    edit: impl FnOnce(&mut Container) -> Result<T, String>,
) -> Result<T, String> {
    let previous = container.index.clone();
    let result = edit(container).and_then(|value| {
        container.commit()?;
        Ok(value)
    });
    if result.is_err() {
        container.index = previous;
    }
    result
}

pub(crate) enum RevisionCheck {
    Save,
    Import,
}

pub(crate) fn check_revision<D: ContentDocument>(
    document: &D,
    expected: Option<u64>,
    check: RevisionCheck,
) -> Result<(), String> {
    let label = D::LABEL.to_ascii_lowercase();
    if expected.is_some_and(|value| document.revision() != value) {
        return Err(match check {
            RevisionCheck::Save => {
                format!("This {label} changed since it was opened. Reload it before saving again.")
            }
            RevisionCheck::Import => {
                format!("This {label} changed during import. Retry the import.")
            }
        });
    }
    Ok(())
}

pub(crate) fn next_revision<D: ContentDocument>(document: &D) -> Result<u64, String> {
    document
        .revision()
        .checked_add(1)
        .ok_or_else(|| format!("{} revision overflow.", D::LABEL))
}
