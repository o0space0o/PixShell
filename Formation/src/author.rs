//! Compile a versioned authoring plan into the native Deep Field library format.

use std::collections::HashSet;
use std::error::Error;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::batch::Batch;
use crate::format::{MAX_FILE_BYTES, MAX_FORMATIONS};
use crate::random::{mix_seed, unit};
use crate::{DeepField, Family, Profile, Recipe, curated};

const PLAN_VERSION: u32 = 1;

/// A library plan with independent variation groups and no external dependencies.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    version: u32,
    name: String,
    #[serde(with = "crate::seed_string")]
    seed: u64,
    groups: Vec<Group>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    id: String,
    count: usize,
    source: Source,
    #[serde(default)]
    overrides: Map<String, Value>,
    #[serde(default)]
    spread: Spread,
    #[serde(default)]
    ranges: Ranges,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Preset(String),
    Recipe(Box<Recipe>),
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Spread {
    shape: f32,
    light: f32,
    motion: f32,
}

impl Default for Spread {
    fn default() -> Self {
        let defaults = Batch::default();
        Self {
            shape: defaults.shape,
            light: defaults.light,
            motion: defaults.motion,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Ranges {
    scale_light_years: Option<[f32; 2]>,
    arms: Option<[u8; 2]>,
    pitch_degrees: Option<[f32; 2]>,
    arm_width: Option<[f32; 2]>,
    asymmetry: Option<[f32; 2]>,
    dust_density: Option<[f32; 2]>,
    temperature_kelvin: Option<[f32; 2]>,
    cluster_stars: Option<[u16; 2]>,
}

#[derive(Debug)]
pub struct AuthoredField {
    pub field: DeepField,
    pub groups: Vec<GroupSummary>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct GroupSummary {
    pub id: String,
    pub family: Family,
    pub count: usize,
}

#[derive(Debug)]
pub struct AuthorError(String);

impl fmt::Display for AuthorError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

impl Error for AuthorError {}

impl Plan {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load(path: impl AsRef<std::path::Path>) -> Result<Self, Box<dyn Error>> {
        use std::{fs::File, io::Read};

        let file = File::open(path)?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        Ok(Self::from_bytes(&bytes)?)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AuthorError> {
        if bytes.len() > MAX_FILE_BYTES {
            return Err(AuthorError(format!(
                "The formation plan can contain up to {} MiB.",
                MAX_FILE_BYTES / (1024 * 1024)
            )));
        }
        let plan: Self = serde_json::from_slice(bytes)
            .map_err(|error| AuthorError(format!("Invalid formation plan. {error}")))?;
        if plan.version != PLAN_VERSION {
            return Err(AuthorError(format!(
                "Formation plan version {} is unsupported. Use version {PLAN_VERSION}.",
                plan.version
            )));
        }
        Ok(plan)
    }

    /// Validate every group and recipe before an author can write the library.
    pub fn generate(self) -> Result<AuthoredField, AuthorError> {
        let mut ids = HashSet::new();
        let mut total = 0usize;
        if self.groups.is_empty() {
            return Err(AuthorError("Add at least one formation group.".into()));
        }
        for group in &self.groups {
            if group.count == 0 || !ids.insert(&group.id) {
                return Err(AuthorError(format!(
                    "Group {} must have a unique ID and at least one formation.",
                    group.id
                )));
            }
            total = total.saturating_add(group.count);
            if total > MAX_FORMATIONS {
                return Err(AuthorError(format!(
                    "A plan can generate up to {MAX_FORMATIONS} formations in total."
                )));
            }
        }
        let mut field = DeepField::new(self.name, Vec::new())
            .map_err(|error| AuthorError(error.to_string()))?;
        field.formations.try_reserve_exact(total).map_err(|_| {
            AuthorError("There is not enough memory for this formation plan.".into())
        })?;
        let presets = curated::library().map_err(|error| AuthorError(error.to_string()))?;
        let mut groups = Vec::with_capacity(self.groups.len());
        let mut seeds = HashSet::with_capacity(total);
        for group in self.groups {
            let (summary, formations) = group.generate(self.seed, &presets)?;
            for recipe in formations {
                if !seeds.insert(recipe.seed) {
                    return Err(AuthorError(format!(
                        "A formation seed collided at {}. Choose a different plan seed.",
                        recipe.id
                    )));
                }
                field.formations.push(recipe);
            }
            groups.push(summary);
        }
        field
            .validate()
            .map_err(|error| AuthorError(error.to_string()))?;
        Ok(AuthoredField { field, groups })
    }
}

impl Group {
    fn generate(
        self,
        plan_seed: u64,
        presets: &DeepField,
    ) -> Result<(GroupSummary, Vec<Recipe>), AuthorError> {
        let id = self.id;
        let result = |detail: &dyn fmt::Display| AuthorError(format!("Group {id}. {detail}"));
        let mut study = match self.source {
            Source::Preset(preset) => presets
                .formations
                .iter()
                .find(|recipe| recipe.id == preset)
                .cloned()
                .ok_or_else(|| result(&format_args!("Unknown preset {preset}.")))?,
            Source::Recipe(recipe) => *recipe,
        };
        let identity = id.bytes().fold(0x160c_925f_a8eb_71cb, |seed, byte| {
            mix_seed(seed ^ u64::from(byte))
        });
        study.id.clone_from(&id);
        study.seed = mix_seed(plan_seed ^ identity);
        study = apply_overrides(study, self.overrides).map_err(|error| result(&error))?;
        study.validate().map_err(|error| result(&error))?;
        self.ranges
            .validate(&study)
            .map_err(|error| result(&error))?;
        self.ranges.apply(&mut study, None);
        let batch = Batch {
            seed: mix_seed(plan_seed ^ identity ^ 0x706c_616e_2d76_6172),
            count: self.count.saturating_sub(1).max(1),
            shape: self.spread.shape,
            light: self.spread.light,
            motion: self.spread.motion,
        };
        let mut formations = Vec::with_capacity(self.count);
        if self.count > 1 {
            let mut variants = batch.generate(&study).map_err(|error| result(&error))?;
            for variant in &mut variants {
                self.ranges.apply(variant, Some(variant.seed));
                variant.validate().map_err(|error| result(&error))?;
            }
            formations.push(study);
            formations.append(&mut variants);
        } else {
            batch.validate(&study).map_err(|error| result(&error))?;
            formations.push(study);
        }
        let family = formations[0].family;
        Ok((
            GroupSummary {
                id,
                family,
                count: self.count,
            },
            formations,
        ))
    }
}

fn apply_overrides(recipe: Recipe, overrides: Map<String, Value>) -> Result<Recipe, AuthorError> {
    if overrides.is_empty() {
        return Ok(recipe);
    }
    for key in ["id", "seed", "family", "generator_revision"] {
        if overrides.contains_key(key) {
            return Err(AuthorError(format!("The override cannot set {key}.")));
        }
    }
    if overrides.contains_key("shape") && recipe.profile.is_some() {
        return Err(AuthorError(
            "Use the family’s profile to set its geometry. Shape controls belong to spiral disks."
                .into(),
        ));
    }
    if let Some(profile) = overrides.get("profile") {
        if !profile.is_object() || recipe.profile.is_none() {
            return Err(AuthorError(
                "A profile override must edit the source family’s profile.".into(),
            ));
        }
    }
    let mut value = serde_json::to_value(recipe).map_err(|error| AuthorError(error.to_string()))?;
    merge(&mut value, Value::Object(overrides));
    serde_json::from_value(value)
        .map_err(|error| AuthorError(format!("Invalid recipe override. {error}")))
}

fn merge(value: &mut Value, updates: Value) {
    match (value, updates) {
        (Value::Object(fields), Value::Object(updates)) => {
            for (name, update) in updates {
                let field = fields.entry(name).or_insert(Value::Null);
                merge(field, update);
            }
        }
        (value, update) => *value = update,
    }
}

impl Ranges {
    fn validate(&self, recipe: &Recipe) -> Result<(), AuthorError> {
        let spiral = matches!(recipe.family, Family::Spiral | Family::BarredSpiral);
        if !spiral
            && (self.arms.is_some()
                || self.pitch_degrees.is_some()
                || self.arm_width.is_some()
                || self.asymmetry.is_some()
                || self.dust_density.is_some())
        {
            return Err(AuthorError(
                "Arm count, pitch, width, asymmetry and dust ranges require a spiral family."
                    .into(),
            ));
        }
        if self.temperature_kelvin.is_some() && recipe.family != Family::Star {
            return Err(AuthorError("A temperature range requires a star.".into()));
        }
        if self.cluster_stars.is_some() && recipe.family != Family::GlobularCluster {
            return Err(AuthorError(
                "A cluster star count range requires a globular cluster.".into(),
            ));
        }
        for (field, range) in [
            ("scale_light_years", self.scale_light_years),
            ("arms", self.arms.map(|bounds| bounds.map(f32::from))),
            ("pitch_degrees", self.pitch_degrees),
            ("arm_width", self.arm_width),
            ("asymmetry", self.asymmetry),
            ("dust_density", self.dust_density),
            ("temperature_kelvin", self.temperature_kelvin),
            (
                "cluster_stars",
                self.cluster_stars.map(|bounds| bounds.map(f32::from)),
            ),
        ] {
            if let Some([low, high]) = range
                && !(low.is_finite() && high.is_finite() && low <= high)
            {
                return Err(AuthorError(format!(
                    "The {field} range needs finite endpoints in ascending order."
                )));
            }
        }
        for endpoint in [0.0, 1.0] {
            let mut edge = recipe.clone();
            self.write(
                &mut edge,
                |_, [low, high], _, _| if endpoint == 0.0 { low } else { high },
            );
            edge.validate()
                .map_err(|error| AuthorError(format!("Invalid range endpoint. {error}")))?;
        }
        Ok(())
    }

    fn apply(&self, recipe: &mut Recipe, seed: Option<u64>) {
        self.write(recipe, |value, [low, high], salt, distribution| {
            let Some(seed) = seed else {
                return value.clamp(low, high);
            };
            if low == high {
                return low;
            }
            let sample = unit(seed, salt, 0);
            match distribution {
                Distribution::Linear => low + (high - low) * sample,
                Distribution::Logarithmic => (low.ln() + (high.ln() - low.ln()) * sample)
                    .exp()
                    .clamp(low, high),
                Distribution::Integer => (low + ((high - low + 1.0) * sample).floor()).min(high),
            }
        });
    }

    fn write(
        &self,
        recipe: &mut Recipe,
        transform: impl Fn(f32, [f32; 2], u64, Distribution) -> f32,
    ) {
        let linear = |value, range: Option<[f32; 2]>, salt| {
            range.map_or(value, |bounds| {
                transform(value, bounds, salt, Distribution::Linear)
            })
        };
        let integer = |value, range: Option<[f32; 2]>, salt| {
            range.map_or(value, |bounds| {
                transform(value, bounds, salt, Distribution::Integer)
            })
        };
        if let Some(scale) = self.scale_light_years {
            recipe.scale_light_years = transform(
                recipe.scale_light_years,
                scale,
                0x644d_1100,
                Distribution::Logarithmic,
            );
        }
        recipe.shape.arms = integer(
            f32::from(recipe.shape.arms),
            self.arms.map(|bounds| bounds.map(f32::from)),
            0x644d_1101,
        ) as u8;
        recipe.shape.pitch_degrees =
            linear(recipe.shape.pitch_degrees, self.pitch_degrees, 0x644d_1102);
        recipe.shape.arm_width = linear(recipe.shape.arm_width, self.arm_width, 0x644d_1103);
        recipe.shape.asymmetry = linear(recipe.shape.asymmetry, self.asymmetry, 0x644d_1104);
        recipe.appearance.dust_density = linear(
            recipe.appearance.dust_density,
            self.dust_density,
            0x644d_1105,
        );
        match &mut recipe.profile {
            Some(Profile::Star {
                temperature_kelvin, ..
            }) => {
                *temperature_kelvin =
                    linear(*temperature_kelvin, self.temperature_kelvin, 0x644d_1106);
            }
            Some(Profile::GlobularCluster { stars, .. }) => {
                *stars = integer(
                    f32::from(*stars),
                    self.cluster_stars.map(|bounds| bounds.map(f32::from)),
                    0x644d_1107,
                ) as u16;
            }
            _ => {}
        }
    }
}

enum Distribution {
    Linear,
    Logarithmic,
    Integer,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn plan(groups: Value) -> Value {
        json!({
            "version": 1,
            "name": "Formation authoring test",
            "seed": "f120982cc41110ad",
            "groups": groups
        })
    }

    fn generate(value: &Value) -> Result<AuthoredField, AuthorError> {
        Plan::from_bytes(&serde_json::to_vec(value).unwrap())?.generate()
    }

    #[test]
    fn independent_studies_survive_reordering_and_extending_the_plan() {
        let groups = json!([
            {
                "id": "blue-arms", "count": 20, "source": {"preset": "whirlpool-study"},
                "overrides": {
                    "shape": {"arms": 4},
                    "appearance": {"gas_color": [1.0, 0.18, 0.41]},
                    "motion": {"fade_in_seconds": 2.0}
                },
                "spread": {"shape": 0.0, "light": 0.0, "motion": 0.0},
                "ranges": {"arms": [3, 5], "arm_width": [0.029, 0.06], "dust_density": [21.0, 21.0]}
            },
            {
                "id": "cool-stars", "count": 20, "source": {"preset": "cool-dwarf-photosphere"},
                "ranges": {"temperature_kelvin": [2500.0, 3800.0], "scale_light_years": [1e-8, 3e-8]}
            }
        ]);
        let initial = generate(&plan(groups.clone())).unwrap();
        let mut expanded = groups;
        expanded[0]["count"] = json!(30);
        expanded.as_array_mut().unwrap().reverse();
        let expanded = generate(&plan(expanded)).unwrap();
        assert_eq!(initial.field.formations[0].id, "blue-arms");
        assert_eq!(initial.field.formations[20].id, "cool-stars");
        assert_eq!(
            initial.field.formations[..20],
            expanded.field.formations[20..40]
        );
        assert_eq!(
            initial.field.formations[20..],
            expanded.field.formations[..20]
        );
        assert_eq!(
            DeepField::from_bytes(&expanded.field.to_bytes().unwrap()).unwrap(),
            expanded.field
        );
        assert_eq!(
            expanded
                .field
                .formations
                .iter()
                .map(|recipe| recipe.seed)
                .collect::<HashSet<_>>()
                .len(),
            50
        );
        let mut counts = HashSet::new();
        for spiral in &initial.field.formations[..20] {
            assert!((3..=5).contains(&spiral.shape.arms));
            assert!((0.029..=0.06).contains(&spiral.shape.arm_width));
            assert_eq!(spiral.appearance.dust_density, 21.0);
            assert_eq!(spiral.appearance.gas_color, [1.0, 0.18, 0.41]);
            assert_eq!(spiral.motion.fade_in_seconds, 2.0);
            let model = crate::compile(spiral).unwrap();
            assert!(
                model
                    .arm_point(usize::from(spiral.shape.arms - 1), 0.6)
                    .is_some()
            );
            assert!(
                model
                    .arm_point(usize::from(spiral.shape.arms), 0.6)
                    .is_none()
            );
            counts.insert(spiral.shape.arms);
        }
        assert_eq!(counts.len(), 3);
        for star in &initial.field.formations[20..] {
            assert!((1e-8..=3e-8).contains(&star.scale_light_years));
            assert!(matches!(
                star.profile,
                Some(Profile::Star { temperature_kelvin, .. })
                    if (2500.0..=3800.0).contains(&temperature_kelvin)
            ));
        }
    }

    #[test]
    fn invalid_groups_and_ineffective_ranges_report_the_offending_configuration() {
        let base = plan(json!([
            {"id": "galaxy", "count": 1, "source": {"preset": "barred-spiral-study"}}
        ]));
        for (field, value, detail) in [
            ("count", json!(0), "at least one"),
            ("spread", json!({"light": 1.1}), "light spread"),
            (
                "overrides",
                json!({"shape": {"wrong": 0.5}}),
                "unknown field",
            ),
            (
                "overrides",
                json!({"seed": "0000000000000001"}),
                "cannot set seed",
            ),
            ("ranges", json!({"arms": [1, 4]}), "shape.arms"),
            ("ranges", json!({"arms": [5, 2]}), "ascending order"),
            (
                "ranges",
                json!({"temperature_kelvin": [4100.0, 9000.0]}),
                "requires a star",
            ),
            ("count", json!(MAX_FORMATIONS + 1), "in total"),
        ] {
            let mut invalid = base.clone();
            invalid["groups"][0][field] = value;
            assert!(generate(&invalid).unwrap_err().to_string().contains(detail));
        }
        let mut invalid = base.clone();
        invalid["version"] = json!(2);
        assert!(
            generate(&invalid)
                .unwrap_err()
                .to_string()
                .contains("unsupported")
        );
    }

    #[test]
    fn an_existing_formation_can_be_the_exact_source_for_a_new_study() {
        let source = Recipe::elliptical("reference-fragment", 31);
        let result = generate(&plan(json!([
            {
                "id": "bespoke-elliptical", "count": 1, "source": {"recipe": source},
                "overrides": {"profile": {"axis_ratio": 0.77}}
            }
        ])))
        .unwrap();
        let recipe = &result.field.formations[0];
        assert_eq!(recipe.family, Family::Elliptical);
        assert_eq!(recipe.id, "bespoke-elliptical");
        assert_ne!(recipe.seed, source.seed);
        assert_eq!(recipe.appearance, source.appearance);
        assert_eq!(recipe.motion, source.motion);
        assert!(
            matches!(recipe.profile, Some(Profile::Elliptical { axis_ratio, .. }) if axis_ratio == 0.77)
        );
    }
}
