//! Compile a versioned authoring plan into the native Deep Field library format.

use std::collections::HashSet;
use std::error::Error;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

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
    #[serde(default)]
    variations: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Preset(String),
    Catalog(String),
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
            Source::Catalog(id) => {
                let entry = crate::catalog::get(&id)
                    .ok_or_else(|| result(&format_args!("Unknown formation type {id}.")))?;
                entry.recipe(entry.default_seed())
            }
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
        let variations =
            prepare_variations(&study, self.variations).map_err(|error| result(&error))?;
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
        apply_variations(&mut formations, &variations).map_err(|error| result(&error))?;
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

/// Return the settings a plan may vary for this recipe, including editable
/// defaults omitted from interchange files.
pub fn variation_fields(recipe: &Recipe) -> Result<Value, AuthorError> {
    let mut recipe_value =
        serde_json::to_value(recipe).map_err(|error| AuthorError(error.to_string()))?;
    let fields = recipe_value
        .as_object_mut()
        .expect("a recipe is a JSON object");
    for key in ["id", "seed", "family", "generator_revision"] {
        fields.remove(key);
    }
    if recipe.profile.is_some() {
        fields.remove("shape");
        fields
            .get_mut("profile")
            .and_then(Value::as_object_mut)
            .expect("a formation profile is a JSON object")
            .remove("kind");
        let appearance = fields
            .get_mut("appearance")
            .and_then(Value::as_object_mut)
            .expect("formation appearance is a JSON object");
        // A globular cluster's young color supplies its giant-star tint
        // in the compact optical model.
        if recipe.family == Family::Cloud {
            appearance.remove("stellar_color");
            appearance.remove("stellar_light");
        } else {
            appearance.retain(|name, _| {
                matches!(name.as_str(), "stellar_color" | "stellar_light")
                    || (name == "young_color" && recipe.family == Family::GlobularCluster)
                    || (name == "dust_density"
                        && recipe.family == Family::Elliptical
                        && recipe.generator_revision >= crate::ELLIPTICAL_STRUCTURE_REVISION)
            });
        }
    }
    let motion = fields
        .get_mut("motion")
        .and_then(Value::as_object_mut)
        .expect("formation motion is a JSON object");
    for (name, value) in [
        ("orbit_axis_ratio", json!(recipe.motion.orbit_axis_ratio)),
        (
            "orbit_inclination_radians",
            json!(recipe.motion.orbit_inclination_radians),
        ),
        (
            "orbit_ascending_node_radians",
            json!(recipe.motion.orbit_ascending_node_radians),
        ),
        ("orbit_retrograde", json!(recipe.motion.orbit_retrograde)),
    ] {
        motion.entry(name).or_insert(value);
    }
    Ok(recipe_value)
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RangeScale {
    #[default]
    Linear,
    Logarithmic,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VariationSpec {
    range: Option<[Value; 2]>,
    choices: Option<Vec<Value>>,
    scale: Option<RangeScale>,
}

enum Draw {
    Scalar([f64; 2], RangeScale),
    Integer([u64; 2], RangeScale),
    Choices(Vec<Value>),
}

struct Variation {
    path: String,
    salt: u64,
    draw: Draw,
}

fn prepare_variations(
    recipe: &Recipe,
    specs: Map<String, Value>,
) -> Result<Vec<Variation>, AuthorError> {
    if specs.is_empty() {
        return Ok(Vec::new());
    }
    let fields = variation_fields(recipe)?;
    for path in specs.keys() {
        if path
            .match_indices('.')
            .any(|(index, _)| specs.contains_key(&path[..index]))
        {
            return Err(AuthorError(format!(
                "Variation {path} overlaps a rule for its parent field."
            )));
        }
    }
    specs
        .into_iter()
        .map(|(path, value)| {
            let error =
                |detail: &dyn fmt::Display| AuthorError(format!("Variation {path}. {detail}"));
            let field = find_field(&fields, &path).ok_or_else(|| {
                error(&"Choose a setting applicable to the source formation family.")
            })?;
            let spec: VariationSpec =
                serde_json::from_value(value).map_err(|source| error(&source))?;
            let draw = Draw::prepare(field, spec).map_err(|detail| error(&detail))?;
            let salt = path.bytes().fold(0x7661_7269_6174_696f, |hash, byte| {
                mix_seed(hash ^ u64::from(byte))
            });
            Ok(Variation { path, salt, draw })
        })
        .collect()
}

fn find_field<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(value, |field, part| match field {
        Value::Array(values) => {
            let index: usize = part.parse().ok()?;
            (index.to_string() == part)
                .then(|| values.get(index))
                .flatten()
        }
        Value::Object(fields) => fields.get(part),
        _ => None,
    })
}

fn write_field(value: &mut Value, path: &str, replacement: Value) {
    let mut field = value;
    for part in path.split('.') {
        field = match field {
            Value::Array(values) => &mut values[part.parse::<usize>().expect("validated index")],
            // Indexing an object inserts an optional setting omitted from serialization.
            _ => &mut field[part],
        };
    }
    *field = replacement;
}

impl Draw {
    fn prepare(field: &Value, spec: VariationSpec) -> Result<Self, &'static str> {
        match (spec.range, spec.choices, spec.scale) {
            (Some(bounds), None, scale) => Self::range(field, bounds, scale.unwrap_or_default()),
            (None, Some(choices), None) => {
                if choices.is_empty() {
                    return Err("Supply at least one choice.");
                }
                choices
                    .into_iter()
                    .map(|choice| normalize_choice(field, choice))
                    .collect::<Result<Vec<_>, _>>()
                    .map(Self::Choices)
            }
            _ => Err("Supply either range or choices. Scale applies to ranges."),
        }
    }

    fn range(
        field: &Value,
        [start, end]: [Value; 2],
        scale: RangeScale,
    ) -> Result<Self, &'static str> {
        let (Some(low), Some(high)) = (start.as_f64(), end.as_f64()) else {
            return Err("Range endpoints must be finite numbers.");
        };
        if !low.is_finite() || !high.is_finite() || low > high {
            return Err("Range endpoints must be finite and in ascending order.");
        }
        if matches!(scale, RangeScale::Logarithmic) && low <= 0.0 {
            return Err("A logarithmic range requires positive endpoints.");
        }
        if field.is_u64() {
            let low = whole(&start).ok_or("This setting needs whole-number endpoints.")?;
            let high = whole(&end).ok_or("This setting needs whole-number endpoints.")?;
            if low > high {
                return Err("Range endpoints must be in ascending order.");
            }
            return Ok(Self::Integer([low, high], scale));
        }
        if field.is_number() {
            return Ok(Self::Scalar([low, high], scale));
        }
        Err("A range requires a numeric setting. Use choices for colors, categories and toggles.")
    }

    fn choose(&self, random: u64) -> Value {
        let fraction = (random >> 11) as f64 * (1.0 / (1_u64 << 53) as f64);
        match self {
            Self::Scalar(bounds, scale) => Value::from(scale.interpolate(*bounds, fraction)),
            Self::Integer([low, high], RangeScale::Linear) => {
                let count = u128::from(*high) - u128::from(*low) + 1;
                let offset = (u128::from(random) * count) >> 64;
                Value::from(low + offset as u64)
            }
            Self::Integer([low, high], scale) => Value::from(
                (scale
                    .interpolate([*low as f64, *high as f64], fraction)
                    .round() as u64)
                    .clamp(*low, *high),
            ),
            Self::Choices(choices) => {
                let index = (u128::from(random) * choices.len() as u128) >> 64;
                choices[index as usize].clone()
            }
        }
    }

    fn probe(
        &self,
        mut test: impl FnMut(Value) -> Result<(), AuthorError>,
    ) -> Result<(), AuthorError> {
        match self {
            Self::Scalar(bounds, _) => bounds
                .iter()
                .try_for_each(|&value| test(Value::from(value))),
            Self::Integer(bounds, _) => bounds
                .iter()
                .try_for_each(|&value| test(Value::from(value))),
            Self::Choices(choices) => choices.iter().try_for_each(|value| test(value.clone())),
        }
    }
}

impl RangeScale {
    fn interpolate(self, [low, high]: [f64; 2], fraction: f64) -> f64 {
        if low == high {
            return low;
        }
        match self {
            Self::Linear => (low * (1.0 - fraction) + high * fraction).clamp(low, high),
            Self::Logarithmic => ((1.0 - fraction) * low.ln() + fraction * high.ln())
                .exp()
                .clamp(low, high),
        }
    }
}

fn whole(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        value
            .as_f64()
            .filter(|value| *value >= 0.0 && *value < u64::MAX as f64 && value.fract() == 0.0)
            .map(|value| value as u64)
    })
}

fn normalize_choice(field: &Value, choice: Value) -> Result<Value, &'static str> {
    if field.is_u64() {
        return whole(&choice)
            .map(Value::from)
            .ok_or("This setting needs whole-number choices.");
    }
    let valid = match field {
        Value::Number(_) => choice.is_number(),
        Value::String(_) => choice.is_string(),
        Value::Bool(_) => choice.is_boolean(),
        Value::Array(expected) => choice.as_array().is_some_and(|components| {
            components.len() == expected.len() && components.iter().all(Value::is_number)
        }),
        _ => return Err("Choose an individual setting or a whole color triplet."),
    };
    valid
        .then_some(choice)
        .ok_or("Each choice must match the setting’s type and color components.")
}

fn apply_variations(recipes: &mut [Recipe], variations: &[Variation]) -> Result<(), AuthorError> {
    if variations.is_empty() {
        return Ok(());
    }
    for (index, recipe) in recipes.iter_mut().enumerate() {
        let error =
            |detail: &dyn fmt::Display| AuthorError(format!("Formation {}. {detail}", recipe.id));
        let mut candidate = serde_json::to_value(&*recipe).map_err(|source| error(&source))?;
        for variation in variations {
            let random = mix_seed(recipe.seed ^ variation.salt);
            write_field(
                &mut candidate,
                &variation.path,
                variation.draw.choose(random),
            );
        }
        if index == 0 {
            // Check every declared option, including the endpoints a given
            // seed might never draw, against the other programmed settings.
            for variation in variations {
                let chosen = find_field(&candidate, &variation.path)
                    .expect("the sampled setting was written")
                    .clone();
                variation.draw.probe(|alternative| {
                    write_field(&mut candidate, &variation.path, alternative);
                    varied_recipe(candidate.clone())
                        .map(|_| ())
                        .map_err(|source| {
                            error(&format_args!("Variation {}. {source}", variation.path))
                        })
                })?;
                write_field(&mut candidate, &variation.path, chosen);
            }
        }
        *recipe = varied_recipe(candidate).map_err(|source| error(&source))?;
    }
    Ok(())
}

fn varied_recipe(value: Value) -> Result<Recipe, AuthorError> {
    let recipe: Recipe =
        serde_json::from_value(value).map_err(|error| AuthorError(error.to_string()))?;
    recipe
        .validate()
        .map_err(|error| AuthorError(error.to_string()))?;
    Ok(recipe)
}

impl Ranges {
    fn validate(&self, recipe: &Recipe) -> Result<(), AuthorError> {
        let spiral = matches!(recipe.family, Family::Spiral | Family::BarredSpiral);
        if !spiral
            && (self.arms.is_some()
                || self.pitch_degrees.is_some()
                || self.arm_width.is_some()
                || self.asymmetry.is_some())
        {
            return Err(AuthorError(
                "Arm count, pitch, width and asymmetry ranges require a spiral family.".into(),
            ));
        }
        if self.dust_density.is_some()
            && !spiral
            && recipe.family != Family::Cloud
            && !(recipe.family == Family::Elliptical
                && recipe.generator_revision >= crate::ELLIPTICAL_STRUCTURE_REVISION)
        {
            return Err(AuthorError(
                "Dust ranges require a model with extinction.".into(),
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

    #[test]
    fn empty_variations_preserve_v1_recipes_and_optional_motion_defaults() {
        let legacy = plan(json!([
            {
                "id": "early-plan", "count": 16, "source": {"preset": "whirlpool-study"},
                "overrides": {"shape": {"arms": 3}},
                "ranges": {"arms": [3, 5], "dust_density": [19, 19]}
            }
        ]));
        let original = generate(&legacy).unwrap().field.to_bytes().unwrap();
        let mut explicit = legacy;
        explicit["groups"][0]["variations"] = json!({});
        let same = generate(&explicit).unwrap();
        assert_eq!(original, same.field.to_bytes().unwrap());
        let recipe = &same.field.formations[0];
        let stored = serde_json::to_value(recipe).unwrap();
        assert!(stored["motion"].get("orbit_retrograde").is_none());
        assert!(stored["motion"].get("orbit_axis_ratio").is_none());
        let editable = variation_fields(recipe).unwrap();
        assert_eq!(editable["motion"]["orbit_retrograde"], false);
        assert_eq!(editable["motion"]["orbit_axis_ratio"], 1.0);
        assert_eq!(editable["motion"]["orbit_inclination_radians"], 0.0);
        assert_eq!(editable["motion"]["orbit_ascending_node_radians"], 0.0);
        assert!(editable.get("seed").is_none());
    }

    #[test]
    fn variation_choices_preserve_palettes_and_program_all_motion_roles() {
        let settings = plan(json!([
            {
                "id": "colored-orbits", "count": 160, "source": {"preset": "whirlpool-study"},
                "ranges": {"arms": [2, 2]},
                "variations": {
                    "shape.arms": {"range": [3.0, 6.0]},
                    "shape.winding": {"choices": ["logarithmic", "variable_pitch"]},
                    "appearance.stellar_color": {"choices": [[0.88, 0.63, 0.48]]},
                    "appearance.young_color.0": {"range": [0.26, 0.66]},
                    "appearance.gas_color": {"choices": [[1.0, 0.21, 0.38], [0.29, 0.82, 0.71]]},
                    "motion.orbit_radius_light_years": {"range": [1, 1024], "scale": "logarithmic"},
                    "motion.orbit_axis_ratio": {"range": [0.11, 0.91]},
                    "motion.orbit_inclination_radians": {"range": [0.0, 1.9]},
                    "motion.orbit_ascending_node_radians": {"range": [-2.7, 2.7]},
                    "motion.orbit_retrograde": {"choices": [true, false]},
                    "motion.rotation_radians_per_second": {"range": [0, 0]},
                    "motion.fade_out_seconds": {"range": [0, 0]},
                    "scale_light_years": {"range": [35000, 54000]}
                }
            }
        ]));
        let authored = generate(&settings).unwrap();
        assert_eq!(authored.field, generate(&settings).unwrap().field);
        let recipes = &authored.field.formations;
        let mut arms = HashSet::new();
        let mut under_geometric_midpoint = 0;
        for recipe in recipes {
            assert!((3..=6).contains(&recipe.shape.arms));
            arms.insert(recipe.shape.arms);
            assert_eq!(recipe.appearance.stellar_color, [0.88, 0.63, 0.48]);
            assert!((0.26..=0.66).contains(&recipe.appearance.young_color[0]));
            assert!([[1.0, 0.21, 0.38], [0.29, 0.82, 0.71]].contains(&recipe.appearance.gas_color));
            assert!((1.0..=1024.0).contains(&recipe.motion.orbit_radius_light_years));
            under_geometric_midpoint += usize::from(recipe.motion.orbit_radius_light_years < 32.0);
            assert!((0.11..=0.91).contains(&recipe.motion.orbit_axis_ratio));
            assert!((0.0..=1.9).contains(&recipe.motion.orbit_inclination_radians));
            assert!((-2.7..=2.7).contains(&recipe.motion.orbit_ascending_node_radians));
            assert_eq!(recipe.motion.rotation_radians_per_second, 0.0);
            assert_eq!(recipe.motion.fade_out_seconds, 0.0);
            assert!((35000.0..=54000.0).contains(&recipe.scale_light_years));
        }
        assert_eq!(arms.len(), 4);
        assert!((60..=100).contains(&under_geometric_midpoint));
        assert!(recipes.iter().any(|recipe| recipe.motion.orbit_retrograde));
        assert!(recipes.iter().any(|recipe| !recipe.motion.orbit_retrograde));
        assert!(
            recipes
                .iter()
                .any(|recipe| recipe.shape.winding == crate::Winding::Logarithmic)
        );
        assert!(
            recipes
                .iter()
                .any(|recipe| recipe.shape.winding == crate::Winding::VariablePitch)
        );
        assert!(
            recipes
                .iter()
                .any(|recipe| recipe.appearance.gas_color[1] > 0.8)
        );
        assert!(
            recipes
                .iter()
                .any(|recipe| recipe.appearance.gas_color[1] < 0.3)
        );
        let mut extended = settings;
        extended["groups"][0]["count"] = json!(240);
        extended["groups"][0]["variations"]["appearance.arm_light"] = json!({"range":[1.25, 4.5]});
        for (original, with_new_rule) in recipes
            .iter()
            .zip(generate(&extended).unwrap().field.formations)
        {
            let mut expected = original.clone();
            expected.appearance.arm_light = with_new_rule.appearance.arm_light;
            assert_eq!(expected, with_new_rule);
        }
    }

    #[test]
    fn profile_variations_validate_together_against_the_real_recipe() {
        let value = plan(json!([
            {
                "id": "flattened-elliptical", "count": 12, "source": {"preset": "elliptical-study"},
                "variations": {
                    "profile.axis_ratio": {"range":[0.83,0.96]},
                    "profile.thickness": {"range":[0.78,0.82]},
                    "profile.sersic_index": {"range":[5,7]},
                    "appearance.stellar_light": {"range":[0.72,1.8]}
                }
            },
            {
                "id": "rich-cluster", "count": 5, "source": {"preset": "hercules-study"},
                "variations": {"profile.stars": {"choices":[1200,1440]}, "profile.temperature_scale":{"range":[1,1]}}
            }
        ]));
        let study = generate(&value).unwrap();
        assert!(study.field.formations[..12].iter().all(|recipe| matches!(
            recipe.profile,
            Some(Profile::Elliptical { axis_ratio, thickness, .. })
                if axis_ratio >= 0.83 && thickness >= 0.78 && thickness <= 0.82
        )));
        assert!(study.field.formations[12..].iter().all(|recipe| matches!(
            recipe.profile,
            Some(Profile::GlobularCluster {
                stars: 1200 | 1440,
                temperature_scale: 1.0,
                ..
            })
        )));
    }

    #[test]
    fn invalid_variations_report_the_setting_and_reject_unused_bad_choices() {
        for (preset, field, rule, detail) in [
            (
                "whirlpool-study",
                "id",
                json!({"choices":["other"]}),
                "applicable",
            ),
            (
                "whirlpool-study",
                "motion.missing",
                json!({"choices":[0]}),
                "applicable",
            ),
            (
                "elliptical-study",
                "shape.arms",
                json!({"range":[2,4]}),
                "applicable",
            ),
            (
                "hercules-study",
                "appearance.gas_light",
                json!({"range":[1,2]}),
                "applicable",
            ),
            (
                "solar-photosphere",
                "profile.kind",
                json!({"choices":["elliptical"]}),
                "applicable",
            ),
            (
                "whirlpool-study",
                "appearance.gas_color.00",
                json!({"range":[0.1,0.2]}),
                "applicable",
            ),
            (
                "whirlpool-study",
                "shape.winding",
                json!({"choices":[]}),
                "at least one",
            ),
            (
                "whirlpool-study",
                "shape.winding",
                json!({"choices":["acos","logarithmic"]}),
                "unknown variant",
            ),
            (
                "whirlpool-study",
                "shape.winding",
                json!({"range":[0,1]}),
                "numeric setting",
            ),
            (
                "whirlpool-study",
                "appearance.gas_color",
                json!({"choices":[[0.1,0.2]]}),
                "color components",
            ),
            (
                "whirlpool-study",
                "appearance.gas_color",
                json!({"choices":[[0.8,0.28,0.39],[-0.1,0.2,0.3]]}),
                "color channels",
            ),
            (
                "whirlpool-study",
                "appearance.stellar_light",
                json!({"range":[15,19]}),
                "finite supported range",
            ),
            (
                "whirlpool-study",
                "shape.arms",
                json!({"range":[2.5,4]}),
                "whole-number",
            ),
            (
                "whirlpool-study",
                "shape.arms",
                json!({"range":[5,3]}),
                "ascending order",
            ),
            (
                "whirlpool-study",
                "motion.orbit_radius_light_years",
                json!({"range":[0,12],"scale":"logarithmic"}),
                "positive endpoints",
            ),
            (
                "whirlpool-study",
                "motion.orbit_retrograde",
                json!({"choices":[0,1]}),
                "match the setting",
            ),
            (
                "whirlpool-study",
                "motion.orbit_retrograde",
                json!({"choices":[true],"range":[0,1]}),
                "either range or choices",
            ),
        ] {
            let value = plan(
                json!([{"id":"invalid","count":1,"source":{"preset":preset},"variations":{(field):rule}}]),
            );
            let error = generate(&value).unwrap_err().to_string();
            assert!(error.contains(field) && error.contains(detail), "{error}");
        }
        let overlap = plan(json!([
            {
                "id": "overlap", "count": 1, "source": {"preset": "whirlpool-study"},
                "variations": {
                    "appearance.gas_color": {"choices":[[1,0.2,0.3]]},
                    "appearance.gas_color.0": {"range":[0.4,0.9]}
                }
            }
        ]));
        assert!(
            generate(&overlap)
                .unwrap_err()
                .to_string()
                .contains("overlaps")
        );
    }
}
