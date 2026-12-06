//! Editable deep field libraries shared by PixShell and the formation studio.

use std::collections::HashSet;
use std::error::Error;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{ModelError, Recipe};

const FILE_FORMAT: &str = "pixshell-deep-field";
pub const SCHEMA_VERSION: u32 = 1;
pub const GENERATOR_VERSION: u32 = crate::GENERATOR_REVISION;
pub const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_FORMATIONS: usize = 32_768;
const MAX_NAME_BYTES: usize = 160;

/// A library in authoring order. Every recipe has a unique ID within the file.
#[derive(Clone, Debug, PartialEq)]
pub struct DeepField {
    pub name: String,
    pub formations: Vec<Recipe>,
}

impl DeepField {
    /// Validate a complete library before offering it to a renderer.
    pub fn new(name: impl Into<String>, formations: Vec<Recipe>) -> Result<Self, FormatError> {
        let field = Self {
            name: name.into(),
            formations,
        };
        field.validate()?;
        Ok(field)
    }

    pub fn validate(&self) -> Result<(), FormatError> {
        if self.name.trim().is_empty()
            || self.name.len() > MAX_NAME_BYTES
            || self.name.chars().any(char::is_control)
        {
            return Err(FormatError::InvalidName);
        }
        if self.formations.len() > MAX_FORMATIONS {
            return Err(FormatError::TooManyFormations);
        }
        let mut ids = HashSet::with_capacity(self.formations.len());
        for recipe in &self.formations {
            recipe
                .validate()
                .map_err(|source| FormatError::InvalidRecipe {
                    id: recipe.id.clone(),
                    source,
                })?;
            if !ids.insert(recipe.id.as_str()) {
                return Err(FormatError::DuplicateId(recipe.id.clone()));
            }
        }
        Ok(())
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, FormatError> {
        check_size(bytes.len())?;
        // Check the header first so a different generator or schema is reported
        // before any version-specific recipe fields are interpreted.
        let header: Header = serde_json::from_slice(bytes)?;
        if header.format != FILE_FORMAT {
            return Err(FormatError::InvalidKind);
        }
        if header.schema_version != SCHEMA_VERSION {
            return Err(FormatError::UnsupportedSchema(header.schema_version));
        }
        if !(1..=GENERATOR_VERSION).contains(&header.generator_version) {
            return Err(FormatError::UnsupportedGenerator(header.generator_version));
        }
        let manifest: Manifest<Vec<Recipe>> = serde_json::from_slice(bytes)?;
        if let Some(recipe) = manifest
            .formations
            .iter()
            .find(|recipe| recipe.generator_revision > header.generator_version)
        {
            return Err(FormatError::InvalidRecipe {
                id: recipe.id.clone(),
                source: ModelError::new(
                    "generator_revision",
                    "formation revision exceeds the library generator version",
                ),
            });
        }
        Self::new(manifest.name, manifest.formations)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, FormatError> {
        self.validate()?;
        let manifest = Manifest {
            format: FILE_FORMAT.to_owned(),
            schema_version: SCHEMA_VERSION,
            generator_version: self
                .formations
                .iter()
                .map(|recipe| recipe.generator_revision)
                .max()
                .unwrap_or(GENERATOR_VERSION),
            name: self.name.clone(),
            formations: self.formations.as_slice(),
        };
        let mut bytes = serde_json::to_vec_pretty(&manifest)?;
        bytes.push(b'\n');
        check_size(bytes.len())?;
        Ok(bytes)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load(path: impl AsRef<std::path::Path>) -> Result<Self, FormatError> {
        use std::{fs::File, io::Read};

        let file = File::open(path)?;
        let length = file.metadata()?.len();
        if length > MAX_FILE_BYTES as u64 {
            return Err(FormatError::FileTooLarge);
        }
        let mut bytes = Vec::with_capacity(length as usize);
        file.take(MAX_FILE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        Self::from_bytes(&bytes)
    }

    /// Stage the validated file beside its destination and replace it in one rename.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save(&self, path: impl AsRef<std::path::Path>) -> Result<(), FormatError> {
        use std::fs::{self, OpenOptions};
        use std::io::Write;
        use std::path::Path;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{SystemTime, UNIX_EPOCH};

        static SAVE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

        let bytes = self.to_bytes()?;
        let path = path.as_ref();
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(directory)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let sequence = SAVE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = directory.join(format!(
            ".Deep field-{}-{stamp}-{sequence}.tmp",
            std::process::id()
        ));
        let written = {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(&bytes).and_then(|()| file.sync_all())
        };
        let replaced = written.and_then(|()| fs::rename(&temporary, path));
        if replaced.is_err() {
            let _ = fs::remove_file(temporary);
        }
        replaced.map_err(FormatError::Io)
    }
}

#[derive(Deserialize)]
struct Header {
    format: String,
    schema_version: u32,
    generator_version: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest<Formations> {
    format: String,
    schema_version: u32,
    generator_version: u32,
    name: String,
    formations: Formations,
}

fn check_size(size: usize) -> Result<(), FormatError> {
    if size > MAX_FILE_BYTES {
        return Err(FormatError::FileTooLarge);
    }
    Ok(())
}

#[derive(Debug)]
pub enum FormatError {
    Io(std::io::Error),
    Json(serde_json::Error),
    InvalidKind,
    UnsupportedSchema(u32),
    UnsupportedGenerator(u32),
    FileTooLarge,
    TooManyFormations,
    InvalidName,
    DuplicateId(String),
    InvalidRecipe { id: String, source: ModelError },
}

impl fmt::Display for FormatError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(output, "Deep field file could not be accessed. {error}"),
            Self::Json(error) => write!(output, "Deep field data is invalid. {error}"),
            Self::InvalidKind => output.write_str("Choose a PixShell deep field file."),
            Self::UnsupportedSchema(0) => output.write_str(
                "Deep field declares invalid file format version 0. Choose a fresh export.",
            ),
            Self::UnsupportedSchema(version) => write!(
                output,
                "Deep field uses file format version {version}. This PixShell build reads file format version {SCHEMA_VERSION}. Open it in a compatible PixShell build."
            ),
            Self::UnsupportedGenerator(0) => output.write_str(
                "Deep field declares invalid formation generator version 0. Choose a fresh export.",
            ),
            Self::UnsupportedGenerator(version) => write!(
                output,
                "Deep field uses formation generator {version}. This PixShell build reads generators 1–{GENERATOR_VERSION}. Open it in a newer PixShell build or ask for a compatible export."
            ),
            Self::FileTooLarge => write!(
                output,
                "A deep field file can contain up to {} MiB.",
                MAX_FILE_BYTES / (1024 * 1024)
            ),
            Self::TooManyFormations => write!(
                output,
                "A deep field library can contain up to {MAX_FORMATIONS} formations."
            ),
            Self::InvalidName => write!(
                output,
                "Give the deep field library a name of up to {MAX_NAME_BYTES} UTF-8 bytes without control characters."
            ),
            Self::DuplicateId(id) => write!(
                output,
                "Formation identifier {id:?} is used more than once."
            ),
            Self::InvalidRecipe { id, source } => write!(output, "Formation {id:?}. {source}"),
        }
    }
}

impl Error for FormatError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::InvalidRecipe { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<std::io::Error> for FormatError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for FormatError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> DeepField {
        DeepField::new(
            "Northern survey",
            vec![
                Recipe::spiral("whirlpool", u64::MAX),
                Recipe::barred_spiral("bar", 17),
            ],
        )
        .unwrap()
    }

    #[test]
    fn preserves_formation_order_and_all_64_seed_bits() {
        let mut original = library();
        original.formations[0].shape.pitch_degrees = f32::from_bits(0x4193_5f68);
        let bytes = original.to_bytes().unwrap();
        assert!(
            std::str::from_utf8(&bytes)
                .unwrap()
                .contains("\"ffffffffffffffff\"")
        );
        let imported = DeepField::from_bytes(&bytes).unwrap();
        assert_eq!(imported.name, original.name);
        assert_eq!(imported.formations[0].id, "whirlpool");
        assert_eq!(imported.formations[0].seed, u64::MAX);
        assert_eq!(imported.formations[1].id, "bar");
        assert_eq!(imported.formations[1].seed, 17);
        assert_eq!(imported, original);
        assert_eq!(imported.to_bytes().unwrap(), bytes);
    }

    #[test]
    fn rejects_incompatible_versions_before_model_decoding() {
        let document = |schema, generator| {
            format!(
                r#"{{"format":"{FILE_FORMAT}","schema_version":{schema},"generator_version":{generator},"new_model":true}}"#
            )
        };
        assert!(matches!(
            DeepField::from_bytes(document(2, 1).as_bytes()),
            Err(FormatError::UnsupportedSchema(2))
        ));
        let newer = GENERATOR_VERSION + 1;
        assert!(matches!(
            DeepField::from_bytes(document(1, newer).as_bytes()),
            Err(FormatError::UnsupportedGenerator(version)) if version == newer
        ));
        assert!(matches!(
            DeepField::from_bytes(document(1, 1).as_bytes()),
            Err(FormatError::Json(_))
        ));
        assert!(matches!(
            DeepField::from_bytes(b"{"),
            Err(FormatError::Json(_))
        ));
    }

    #[test]
    fn compatibility_errors_explain_which_version_failed_and_how_to_open_the_field() {
        let newer = GENERATOR_VERSION + 1;
        let future = FormatError::UnsupportedGenerator(newer).to_string();
        assert!(future.contains(&format!("formation generator {newer}")));
        assert!(future.contains(&format!(
            "This PixShell build reads generators 1–{GENERATOR_VERSION}"
        )));
        assert!(future.contains("newer PixShell build"));

        let different_schema = FormatError::UnsupportedSchema(SCHEMA_VERSION + 1).to_string();
        assert!(different_schema.contains(&format!("reads file format version {SCHEMA_VERSION}")));
        assert!(different_schema.contains("compatible PixShell build"));

        for invalid in [
            FormatError::UnsupportedGenerator(0),
            FormatError::UnsupportedSchema(0),
        ] {
            let message = invalid.to_string();
            assert!(message.contains("invalid"));
            assert!(message.contains("fresh export"));
        }
    }

    #[test]
    fn legacy_libraries_keep_their_recipe_revision_and_new_models_round_trip() {
        let current = DeepField::new("Review", vec![Recipe::spiral("disk", 71)]).unwrap();
        let mut legacy: serde_json::Value =
            serde_json::from_slice(&current.to_bytes().unwrap()).unwrap();
        legacy["generator_version"] = 1.into();
        assert!(matches!(
            DeepField::from_bytes(&serde_json::to_vec(&legacy).unwrap()),
            Err(FormatError::InvalidRecipe { .. })
        ));
        legacy["formations"][0]
            .as_object_mut()
            .unwrap()
            .remove("generator_revision");
        let loaded = DeepField::from_bytes(&serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(loaded.formations[0].generator_revision, 1);
        assert_eq!(
            serde_json::from_slice::<Header>(&loaded.to_bytes().unwrap())
                .unwrap()
                .generator_version,
            1
        );
        assert_eq!(
            loaded,
            DeepField::from_bytes(&loaded.to_bytes().unwrap()).unwrap()
        );
        assert_eq!(
            current,
            DeepField::from_bytes(&current.to_bytes().unwrap()).unwrap()
        );
    }

    #[test]
    fn rejects_duplicate_ids_unknown_fields_and_invalid_models() {
        let mut document: serde_json::Value =
            serde_json::from_slice(&library().to_bytes().unwrap()).unwrap();
        document["formations"][1]["id"] = "whirlpool".into();
        let bytes = |document: &serde_json::Value| serde_json::to_vec(document).unwrap();
        assert!(matches!(
            DeepField::from_bytes(&bytes(&document)),
            Err(FormatError::DuplicateId(id)) if id == "whirlpool"
        ));
        document["formations"][1]["id"] = "bar".into();
        document["formations"][1]["scale_light_years"] = 0.into();
        assert!(matches!(
            DeepField::from_bytes(&bytes(&document)),
            Err(FormatError::InvalidRecipe { id, .. }) if id == "bar"
        ));
        document["additional_field"] = true.into();
        assert!(matches!(
            DeepField::from_bytes(&bytes(&document)),
            Err(FormatError::Json(_))
        ));
    }

    #[test]
    fn enforces_library_bounds() {
        assert!(matches!(
            check_size(MAX_FILE_BYTES + 1),
            Err(FormatError::FileTooLarge)
        ));
        assert!(matches!(
            DeepField::new("\t", vec![]),
            Err(FormatError::InvalidName)
        ));
        assert!(matches!(
            DeepField::new(
                "Large library",
                vec![Recipe::spiral("spiral", 0); MAX_FORMATIONS + 1]
            ),
            Err(FormatError::TooManyFormations)
        ));
        assert!(DeepField::new("Empty library", vec![]).is_ok());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn replaces_valid_saved_files_and_keeps_them_after_failed_validation() {
        use std::fs;
        use std::time::{SystemTime, UNIX_EPOCH};

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "Deep field test {} {stamp}.deepfield",
            std::process::id()
        ));
        let mut field = library();
        field.save(&path).unwrap();
        field.name = "Southern survey".into();
        field.save(&path).unwrap();
        field.name.clear();
        assert!(matches!(field.save(&path), Err(FormatError::InvalidName)));
        let imported = DeepField::load(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(imported.name, "Southern survey");
    }
}
