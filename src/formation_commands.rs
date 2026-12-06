//! Headless entry points for the same recipes and renderer as Formation studio.

use std::error::Error;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Write, stdout};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) use pixshell_formation::volume::formation_guides;
use pixshell_formation::volume::{Channels, View, Volume};
use pixshell_formation::{
    CloudShape, DeepField, Family, Recipe, SUPPORTED_FAMILIES, Winding,
    author::{AuthoredField, Plan, variation_fields},
    batch::Batch,
    catalog, compile, curated,
    format::{GENERATOR_VERSION, MAX_FILE_BYTES, MAX_FORMATIONS, SCHEMA_VERSION},
};
use serde_json::{Map, Value, json};

const HELP: &str = "Formation studio commands\n\
    pixshell --formations families\n\
    pixshell --formations catalog\n\
    pixshell --formations catalog-library OUTPUT.deepfield [first-flight]\n\
    pixshell --formations describe [FAMILY]\n\
    pixshell --formations presets\n\
    pixshell --formations plan-example\n\
    pixshell --formations validate-plan PLAN.json\n\
    pixshell --formations author PLAN.json OUTPUT.deepfield\n\
    pixshell --formations review INPUT.deepfield NEW_FOLDER [FORMATION_ID ...]\n\
    pixshell --formations library OUTPUT.deepfield\n\
    pixshell --formations inspect INPUT.deepfield [FORMATION_ID]\n\
    pixshell --formations generate FAMILY FORMATION_ID HEX_SEED OUTPUT.deepfield\n\
    pixshell --formations variants INPUT.deepfield FORMATION_ID COUNT HEX_SEED OUTPUT.deepfield [SHAPE LIGHT MOTION]\n\
    pixshell --formations render INPUT.deepfield FORMATION_ID NEW_FOLDER WIDTH HEIGHT [AZIMUTH ELEVATION SECONDS EXPOSURE]\n\
    Angles use degrees. Exposure and variant spreads are decimal values.";

pub(crate) fn run(args: &[OsString]) -> Result<(), Box<dyn Error>> {
    let mut output = stdout().lock();
    match args.first().and_then(|arg| arg.to_str()) {
        None | Some("help" | "--help") if args.len() <= 1 => {
            writeln!(output, "{HELP}")?;
        }
        Some("families") if args.len() == 1 => {
            serde_json::to_writer_pretty(&mut output, SUPPORTED_FAMILIES)?;
            writeln!(output)?;
        }
        Some("catalog") if args.len() == 1 => {
            serde_json::to_writer_pretty(&mut output, catalog::entries())?;
            writeln!(output)?;
        }
        Some("catalog-library")
            if args.len() == 2 || (args.len() == 3 && args[2] == "first-flight") =>
        {
            let destination = Path::new(&args[1]);
            if destination.try_exists()? {
                return Err(
                    "Choose a new Deep Field filename to preserve the existing library.".into(),
                );
            }
            catalog::library(args.len() == 3)?.save(destination)?;
        }
        Some("describe") if matches!(args.len(), 1 | 2) => {
            let family = args.get(1).map(formation_family).transpose()?;
            serde_json::to_writer_pretty(&mut output, &describe(family)?)?;
            writeln!(output)?;
        }
        Some("presets") if args.len() == 1 => {
            let library = curated::library()?;
            let presets: Vec<_> = library
                .formations
                .iter()
                .map(|recipe| {
                    json!({
                        "id": recipe.id, "family": recipe.family, "name": recipe.display_name()
                    })
                })
                .collect();
            serde_json::to_writer_pretty(&mut output, &presets)?;
            writeln!(output)?;
        }
        Some("plan-example") if args.len() == 1 => {
            serde_json::to_writer_pretty(&mut output, &plan_example())?;
            writeln!(output)?;
        }
        Some("validate-plan") if args.len() == 2 => {
            let authored = Plan::load(&args[1])?.generate()?;
            serde_json::to_writer_pretty(&mut output, &validate_authored_plan(&authored)?)?;
            writeln!(output)?;
        }
        Some("author") if args.len() == 3 => {
            let authored = Plan::load(&args[1])?.generate()?;
            let destination = Path::new(&args[2]);
            if destination.try_exists()? {
                return Err(
                    "Choose a new Deep Field filename to preserve the existing file.".into(),
                );
            }
            authored.field.save(destination)?;
            serde_json::to_writer_pretty(
                &mut output,
                &json!({
                    "version": 1,
                    "library": destination,
                    "name": authored.field.name,
                    "formation_count": authored.field.formations.len(),
                    "groups": authored.groups
                }),
            )?;
            writeln!(output)?;
        }
        Some("review") if args.len() >= 3 => {
            let library = DeepField::load(&args[1])?;
            let destination = Path::new(&args[2]);
            let mut selected = Vec::new();
            if args.len() == 3 {
                for family in SUPPORTED_FAMILIES {
                    if let Some(recipe) = library
                        .formations
                        .iter()
                        .find(|recipe| recipe.family == *family)
                    {
                        selected.push(recipe);
                    }
                }
            } else {
                let mut ids = std::collections::HashSet::with_capacity(args.len() - 3);
                for id in &args[3..] {
                    let id = string(id)?;
                    if !ids.insert(id) {
                        return Err(
                            format!("Review formation {id} was selected more than once.").into(),
                        );
                    }
                    selected.push(find(&library, id)?);
                }
            }
            let manifest = review(destination, &library, &selected)?;
            serde_json::to_writer_pretty(&mut output, &manifest)?;
            writeln!(output)?;
        }
        Some("library") if args.len() == 2 => curated::library()?.save(&args[1])?,
        Some("inspect") if matches!(args.len(), 2 | 3) => {
            let library = DeepField::load(&args[1])?;
            if let Some(id) = args.get(2) {
                serde_json::to_writer_pretty(&mut output, find(&library, string(id)?)?)?;
            } else {
                output.write_all(&library.to_bytes()?)?;
                return Ok(());
            }
            writeln!(output)?;
        }
        Some("generate") if args.len() == 5 => {
            let family = formation_family(&args[1])?;
            let library = curated::library()?;
            let mut preset = library
                .formations
                .into_iter()
                .find(|item| item.family == family)
                .ok_or("No generation preset is registered for this family.")?;
            preset.id = string(&args[2])?.into();
            preset.seed = seed(&args[3])?;
            DeepField::new("Generated formation", vec![preset])?.save(&args[4])?;
        }
        Some("variants") if matches!(args.len(), 6 | 9) => {
            let library = DeepField::load(&args[1])?;
            let template = find(&library, string(&args[2])?)?;
            let mut batch = Batch {
                count: string(&args[3])?.parse()?,
                seed: seed(&args[4])?,
                ..Batch::default()
            };
            if args.len() == 9 {
                batch.shape = number(&args[6])?;
                batch.light = number(&args[7])?;
                batch.motion = number(&args[8])?;
            }
            DeepField::new("Generated variants", batch.generate(template)?)?.save(&args[5])?;
        }
        Some("render") if matches!(args.len(), 6 | 10) => {
            let library = DeepField::load(&args[1])?;
            let recipe = find(&library, string(&args[2])?)?;
            let size = [string(&args[4])?.parse()?, string(&args[5])?.parse()?];
            let mut view = View::default();
            let mut seconds = 0.0;
            if args.len() == 10 {
                let azimuth = number(&args[6])?;
                let elevation = number(&args[7])?;
                let exposure = number(&args[9])?;
                if !(-360.0..=360.0).contains(&azimuth)
                    || !(-90.0..=90.0).contains(&elevation)
                    || !(0.05..=8.0).contains(&exposure)
                {
                    return Err("Choose an azimuth within ±360°, elevation within ±90°, and exposure from 0.05 to 8.".into());
                }
                view.azimuth_radians = azimuth.to_radians();
                view.elevation_radians = elevation.to_radians();
                seconds = f64::from(number(&args[8])?);
                view.exposure = exposure;
            }
            baseline(
                Path::new(&args[3]),
                recipe,
                Inspection {
                    view,
                    seconds,
                    ..Inspection::default()
                },
                size,
            )?;
        }
        _ => return Err("Invalid formation command. Run pixshell --formations help.".into()),
    }
    Ok(())
}

fn formation_family(arg: &OsString) -> Result<Family, Box<dyn Error>> {
    let value = string(arg)?;
    serde_json::from_value(json!(value)).map_err(|_| {
        format!("Unknown formation family {value}. Run pixshell --formations families.").into()
    })
}

fn describe(selected: Option<Family>) -> Result<Value, Box<dyn Error>> {
    let catalog = curated::library()?;
    let mut families = Vec::new();
    for &family in SUPPORTED_FAMILIES {
        if selected.is_some_and(|selected| selected != family) {
            continue;
        }
        let presets: Vec<_> = catalog
            .formations
            .iter()
            .filter(|recipe| recipe.family == family)
            .collect();
        let template = presets
            .first()
            .ok_or("No preset is registered for this formation family.")?;
        let editable = variation_fields(template)?;
        let mut recipe = serde_json::to_value(template)?;
        recipe["motion"] = editable["motion"].clone();
        let geometry = if template.profile.is_some() {
            "profile"
        } else {
            "shape"
        };
        let mut fields = Map::new();
        if let Some(keys) = editable.as_object() {
            for (key, value) in keys {
                describe_field(key, value, &mut fields);
            }
        }
        families.push(json!({
            "family": family,
            "geometry": geometry,
            "profile_kind": recipe["profile"]["kind"],
            "presets": presets.iter().map(|recipe| recipe.id.as_str()).collect::<Vec<_>>(),
            "fields": fields,
            "source": {"recipe": recipe}
        }));
    }

    Ok(json!({
        "version": 1,
        "supported_families": SUPPORTED_FAMILIES,
        "seed": {
            "type": "string", "encoding": "hexadecimal", "case": "lowercase", "digits": 16,
            "example": "601fc147f1b26620"
        },
        "deep_field_limits": {
            "schema_version": SCHEMA_VERSION, "generator_version": GENERATOR_VERSION,
            "max_formations": MAX_FORMATIONS, "max_file_bytes": MAX_FILE_BYTES
        },
        "plan": {
            "example_command": "pixshell --formations plan-example",
            "validation_command": "pixshell --formations validate-plan PLAN.json",
            "group_source": "Choose source.preset, source.catalog, or a full source.recipe.",
            "identity": "The plan assigns each recipe's ID and seed. Its family and profile kind come from the source.",
            "overrides": "Apply nested recipe edits before generating variants.",
            "variation_paths": "Choose a numeric range or explicit choices for each dot-separated path. Use either a whole RGB value or its separate channels in the same group.",
            "variations": {
                "motion.rotation_radians_per_second": {"range": [-0.08, 0.08]},
                "motion.orbit_period_seconds": {"range": [60.0, 360.0], "scale": "logarithmic"},
                "motion.orbit_retrograde": {"choices": [false, true]},
                "appearance.stellar_color": {"choices": [[1.0, 0.7, 0.4], [0.45, 0.75, 1.0]]}
            },
            "constraints": [
                "The start and end fades must fit within the transition duration.",
                "An elliptical formation's thickness cannot exceed its axis ratio.",
                "Use validate-plan to check values and their combinations against the formation model."
            ]
        },
        "families": families
    }))
}

fn describe_field(path: &str, value: &Value, fields: &mut Map<String, Value>) {
    if let Some(children) = value.as_object() {
        for (key, value) in children {
            if key != "kind" {
                describe_field(&format!("{path}.{key}"), value, fields);
            }
        }
        return;
    }
    let kind = match value {
        Value::Array(_) => "linear_rgb",
        Value::Bool(_) => "boolean",
        Value::String(_) => "choice",
        Value::Number(number) if number.is_i64() || number.is_u64() => "integer",
        Value::Number(_) => "number",
        _ => return,
    };
    let mut field = json!({"type": kind, "default": value});
    let unit = if path.ends_with("_radians_per_second") {
        "radians per second"
    } else if path.ends_with("_radians") {
        "radians"
    } else if path.ends_with("_seconds") {
        "seconds"
    } else if path.ends_with("_degrees") {
        "degrees"
    } else if path.ends_with("_kelvin") {
        "kelvin"
    } else if path.ends_with("_light_years") {
        "light-years"
    } else if path.ends_with("_color") {
        "linear RGB"
    } else {
        ""
    };
    if !unit.is_empty() {
        field["unit"] = json!(unit);
    }
    if path == "shape.winding" {
        field["choices"] = json!([Winding::Logarithmic, Winding::VariablePitch]);
    }
    if path == "profile.shape" {
        field["choices"] = json!(CloudShape::ALL);
    }
    if path == "scale_light_years" {
        field["description"] = json!("Physical radius of the formation.");
    }
    if let Some(components) = value.as_array() {
        field["components"] = json!(["red", "green", "blue"]);
        for (index, default) in components.iter().enumerate() {
            fields.insert(
                format!("{path}.{index}"),
                json!({
                    "type": "number", "unit": "linear RGB channel", "default": default
                }),
            );
        }
    }
    fields.insert(path.into(), field);
}

fn validate_authored_plan(authored: &AuthoredField) -> Result<Value, Box<dyn Error>> {
    // Check the serialized byte limit exactly as the eventual export does.
    let serialized_bytes = authored.field.to_bytes()?.len();
    let families: Vec<_> = SUPPORTED_FAMILIES
        .iter()
        .filter_map(|family| {
            let count: usize = authored
                .groups
                .iter()
                .filter(|group| &group.family == family)
                .map(|group| group.count)
                .sum();
            (count > 0).then(|| json!({"family": family, "count": count}))
        })
        .collect();
    Ok(json!({
        "version": 1,
        "valid": true,
        "name": authored.field.name,
        "formation_count": authored.field.formations.len(),
        "serialized_bytes": serialized_bytes,
        "families": families,
        "groups": authored.groups
    }))
}

fn plan_example() -> Value {
    json!({
        "version": 1,
        "name": "Deep field formation survey",
        "seed": "601fc147f1b26620",
        "groups": [
            {
                "id": "blue-spiral", "count": 160, "source": {"preset": "whirlpool-study"},
                "overrides": {
                    "shape": {"winding": "variable_pitch", "arms": 3, "asymmetry": 0.78},
                    "appearance": {"young_color": [0.24, 0.54, 1.0], "gas_color": [1.0, 0.18, 0.36]},
                    "motion": {"rotation_radians_per_second": 0.04, "fade_in_seconds": 1.5}
                },
                "spread": {"shape": 0.36, "light": 0.22, "motion": 0.0},
                "ranges": {"arms": [2, 5], "pitch_degrees": [12.0, 35.0], "arm_width": [0.03, 0.09], "dust_density": [15.0, 34.0]},
                "variations": {
                    "shape.winding": {"choices": ["logarithmic", "variable_pitch"]},
                    "appearance.gas_color": {"choices": [[1.0, 0.18, 0.36], [0.16, 0.72, 1.0], [0.65, 0.21, 1.0]]},
                    "motion.orbit_radius_light_years": {"range": [0.0, 1100.0]},
                    "motion.orbit_period_seconds": {"range": [60.0, 360.0], "scale": "logarithmic"},
                    "motion.orbit_axis_ratio": {"range": [0.35, 1.0]},
                    "motion.orbit_retrograde": {"choices": [false, true]}
                }
            },
            {
                "id": "gold-barred-spiral", "count": 96, "source": {"preset": "barred-spiral-study"},
                "overrides": {"appearance": {"stellar_color": [1.0, 0.66, 0.37], "stellar_light": 4.0}},
                "ranges": {"arms": [2, 4], "asymmetry": [0.35, 0.8]}
            },
            {
                "id": "amber-elliptical", "count": 96, "source": {"preset": "elliptical-study"},
                "overrides": {"profile": {"sersic_index": 4.8}, "appearance": {"stellar_color": [1.0, 0.65, 0.38]}},
                "ranges": {"scale_light_years": [22000.0, 210000.0]}
            },
            {
                "id": "resolved-cluster", "count": 64, "source": {"preset": "hercules-study"},
                "overrides": {"profile": {"giant_fraction": 0.17}},
                "ranges": {"cluster_stars": [480, 1536]}
            },
            {
                "id": "cool-dwarf", "count": 192, "source": {"preset": "cool-dwarf-photosphere"},
                "ranges": {"temperature_kelvin": [2500.0, 4000.0], "scale_light_years": [1.0e-8, 4.0e-8]}
            },
            {
                "id": "solar-star", "count": 192, "source": {"preset": "solar-photosphere"},
                "ranges": {"temperature_kelvin": [4800.0, 6800.0], "scale_light_years": [4.5e-8, 1.0e-7]}
            },
            {
                "id": "hot-blue-star", "count": 192, "source": {"preset": "hot-blue-photosphere"},
                "ranges": {"temperature_kelvin": [10000.0, 32000.0], "scale_light_years": [1.5e-7, 9.0e-7]}
            },
            {
                "id": "layered-planetary-shell", "count": 16, "source": {"catalog": "helix-nebula"},
                "spread": {"shape": 0.16, "light": 0.12, "motion": 0.0},
                "variations": {
                    "profile.thickness": {"range": [0.07, 0.15]},
                    "profile.structure": {"range": [0.40, 0.78]}
                }
            }
        ]
    })
}

fn review(
    folder: &Path,
    library: &DeepField,
    selected: &[&Recipe],
) -> Result<serde_json::Value, Box<dyn Error>> {
    if selected.is_empty() {
        return Err("The Deep Field library contains no formations to review.".into());
    }
    if folder.try_exists()? {
        return Err("Choose a new review folder to preserve the existing files.".into());
    }
    let stage = staging_folder(folder, "review")?;
    let render_target = [1920, 1080];
    let mut rendered = Vec::with_capacity(selected.len());
    let output = (|| {
        let mut entries = Vec::with_capacity(selected.len());
        for recipe in selected {
            let subfolder = format!("Formation {}", recipe.id);
            let seconds = f64::from(recipe.motion.fade_in_seconds);
            baseline(
                &stage.join(&subfolder),
                recipe,
                Inspection {
                    seconds,
                    ..Inspection::default()
                },
                render_target,
            )?;
            entries.push(json!({
                "id": recipe.id,
                "family": recipe.family,
                "inspection": format!("{subfolder}/Inspection.json"),
                "image": format!("{subfolder}/Formation.png")
            }));
            rendered.push(subfolder);
        }
        let manifest = json!({
            "version": 1, "name": library.name, "physical_pixels": render_target, "formations": entries
        });
        let mut file = create(&stage.join("Review.json"))?;
        serde_json::to_writer_pretty(&mut file, &manifest)?;
        writeln!(file)?;
        file.flush()?;
        drop(file);
        fs::rename(&stage, folder)?;
        Ok(manifest)
    })();
    if output.is_err() {
        for subfolder in rendered {
            clean_baseline(&stage.join(subfolder));
        }
        let _ = fs::remove_file(stage.join("Review.json"));
        let _ = fs::remove_dir(stage);
    }
    output
}

fn string(arg: &OsString) -> Result<&str, Box<dyn Error>> {
    arg.to_str()
        .ok_or_else(|| "Expected a UTF-8 argument.".into())
}

pub(crate) fn seed(arg: &OsString) -> Result<u64, Box<dyn Error>> {
    let value = string(arg)?.trim_start_matches("0x");
    Ok(u64::from_str_radix(value, 16)?)
}

fn number(arg: &OsString) -> Result<f32, Box<dyn Error>> {
    let value = string(arg)?.parse::<f32>()?;
    value
        .is_finite()
        .then_some(value)
        .ok_or_else(|| "Expected a finite decimal value.".into())
}

fn find<'a>(library: &'a DeepField, id: &str) -> Result<&'a Recipe, Box<dyn Error>> {
    library
        .formations
        .iter()
        .find(|entry| entry.id == id)
        .ok_or_else(|| format!("The deep field does not contain {id}.").into())
}

#[derive(Clone, Copy)]
pub(crate) struct Inspection {
    pub(crate) view: View,
    pub(crate) seconds: f64,
    pub(crate) bounds: bool,
    pub(crate) skeleton: bool,
    pub(crate) follow: bool,
    pub(crate) resolution: usize,
}

impl Default for Inspection {
    fn default() -> Self {
        Self {
            view: View::default(),
            seconds: 0.0,
            bounds: false,
            skeleton: false,
            follow: true,
            resolution: 160,
        }
    }
}

pub(crate) fn load_inspection(path: &Path) -> Result<(Recipe, Inspection), Box<dyn Error>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(8193).read_to_end(&mut bytes)?;
    if bytes.len() > 8192 {
        return Err("The inspection metadata is too large.".into());
    }
    let metadata: serde_json::Value = serde_json::from_slice(&bytes)?;
    if metadata["version"].as_u64() != Some(1) {
        return Err("This inspection uses an unsupported version.".into());
    }
    let field = DeepField::load(path.with_file_name("Formation.deepfield"))?;
    let [recipe]: [Recipe; 1] = field
        .formations
        .try_into()
        .map_err(|_| "An inspection contains one formation.")?;
    if metadata["formation"].as_str() != Some(recipe.id.as_str())
        || metadata["seed"].as_str() != Some(format!("{:016x}", recipe.seed).as_str())
    {
        return Err("The inspection settings and formation recipe do not match.".into());
    }
    let numeric = |key: &str, low, high| -> Result<f64, Box<dyn Error>> {
        metadata[key]
            .as_f64()
            .filter(|value| (low..=high).contains(value))
            .ok_or_else(|| format!("Invalid inspection setting {key}.").into())
    };
    let mode = metadata["view"]
        .as_str()
        .ok_or("The inspection has no diagnostic layer.")?;
    let channels = match mode {
        "Rendered" | "Skeleton" => Channels::Composite,
        "Stars" => Channels::Stars,
        "Gas" => Channels::Gas,
        "Dust" => Channels::Dust,
        _ => return Err("The inspection uses an unsupported diagnostic layer.".into()),
    };
    let settings = Inspection {
        view: View {
            azimuth_radians: numeric("azimuth_radians", -6.284, 6.284)? as f32,
            elevation_radians: numeric("elevation_radians", -1.571, 1.571)? as f32,
            distance: numeric("camera_distance_radii", 0.25, 13.0)? as f32,
            exposure: numeric("exposure", 0.0499, 8.0)? as f32,
            channels,
            ..View::default()
        },
        seconds: numeric("seconds", 0.0, f64::from(recipe.motion.duration_seconds))?,
        skeleton: mode == "Skeleton",
        bounds: metadata["show_bounds"]
            .as_bool()
            .ok_or("Invalid bounds setting.")?,
        follow: metadata["follow_center"]
            .as_bool()
            .ok_or("Invalid orbit framing setting.")?,
        resolution: metadata["spatial_samples"]
            .as_u64()
            .filter(|samples| (24..=160).contains(samples))
            .ok_or("Invalid density sample count.")? as usize,
    };
    Ok((recipe, settings))
}

pub(crate) fn baseline(
    folder: &Path,
    recipe: &Recipe,
    inspection: Inspection,
    [width, height]: [u32; 2],
) -> Result<(), Box<dyn Error>> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > 7680 * 4320 || width > 7680 || height > 7680 {
        return Err("Choose a nonempty frame within the 8K pixel budget.".into());
    }
    if folder.try_exists()? {
        return Err("Choose a new baseline folder to preserve the existing files.".into());
    }
    if !(0.0..=f64::from(recipe.motion.duration_seconds)).contains(&inspection.seconds) {
        return Err("Choose a time within the formation timeline.".into());
    }
    let requested = inspection.view;
    let mut view = requested;
    let pose = recipe.motion.pose_at(inspection.seconds);
    view.azimuth_radians -= pose.rotation_radians;
    view.exposure *= pose.intensity.max(f32::MIN_POSITIVE);
    if !inspection.follow {
        view.center_offset = pose
            .orbit_offset_light_years
            .map(|value| value / recipe.scale_light_years);
    }
    let model = compile(recipe)?;
    let volume = Volume::build(&model, inspection.resolution)?;
    let mut rgba = vec![0; pixels as usize * 4];
    volume.render(view, [width, height], &mut rgba)?;
    if inspection.bounds || inspection.skeleton {
        formation_guides(
            &model,
            inspection.skeleton,
            inspection.bounds,
            |position, color| {
                let Some([x, y]) = view.project(position, [width, height]) else {
                    return;
                };
                if x >= 0.0 && y >= 0.0 && x < width as f32 && y < height as f32 {
                    let index = (y as usize * width as usize + x as usize) * 4;
                    for (destination, light) in rgba[index..index + 3].iter_mut().zip(color) {
                        *destination = destination.saturating_add((95.0 * light.sqrt()) as u8);
                    }
                }
            },
        );
    }
    let stage = staging_folder(folder, "baseline")?;
    let output = write_baseline(&stage, recipe, inspection, [width, height], &rgba)
        .and_then(|()| fs::rename(&stage, folder).map_err(Into::into));
    if output.is_err() {
        clean_baseline(&stage);
    }
    output
}

fn staging_folder(folder: &Path, purpose: &str) -> Result<std::path::PathBuf, Box<dyn Error>> {
    static STAGING_SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let sequence = STAGING_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let stage = folder.with_file_name(format!(
        ".PixShell {purpose}-{}-{stamp}-{sequence}",
        std::process::id()
    ));
    fs::create_dir(&stage)?;
    Ok(stage)
}

fn clean_baseline(folder: &Path) {
    for file in ["Formation.deepfield", "Inspection.json", "Formation.png"] {
        let _ = fs::remove_file(folder.join(file));
    }
    let _ = fs::remove_dir(folder);
}

fn write_baseline(
    folder: &Path,
    recipe: &Recipe,
    inspection: Inspection,
    [width, height]: [u32; 2],
    rgba: &[u8],
) -> Result<(), Box<dyn Error>> {
    let requested = inspection.view;
    DeepField::new("Formation baseline", vec![recipe.clone()])?
        .save(folder.join("Formation.deepfield"))?;
    let mut metadata = create(&folder.join("Inspection.json"))?;
    serde_json::to_writer_pretty(
        &mut metadata,
        &json!({
            "version": 1,
            "formation": recipe.id,
            "seed": format!("{:016x}", recipe.seed),
            "physical_pixels": [width, height],
            "spatial_samples": inspection.resolution,
            "seconds": inspection.seconds,
            "azimuth_radians": requested.azimuth_radians,
            "elevation_radians": requested.elevation_radians,
            "camera_distance_radii": requested.distance,
            "exposure": requested.exposure,
            "show_bounds": inspection.bounds,
            "follow_center": inspection.follow,
            "view": match requested.channels {
                Channels::Composite if inspection.skeleton => "Skeleton",
                Channels::Composite => "Rendered", Channels::Stars => "Stars",
                Channels::Gas => "Gas", Channels::Dust => "Dust",
            },
        }),
    )?;
    writeln!(metadata)?;
    metadata.flush()?;
    let mut encoder = png::Encoder::new(create(&folder.join("Formation.png"))?, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png = encoder.write_header()?;
    png.write_image_data(rgba)?;
    png.finish()?;
    Ok(())
}

fn create(path: &Path) -> std::io::Result<BufWriter<File>> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(BufWriter::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn description_uses_valid_recipe_templates_and_the_appropriate_controls() {
        let all = describe(None).unwrap();
        assert_eq!(
            all["families"].as_array().unwrap().len(),
            SUPPORTED_FAMILIES.len()
        );
        for &family in SUPPORTED_FAMILIES {
            let description = describe(Some(family)).unwrap();
            let families = description["families"].as_array().unwrap();
            assert_eq!(families.len(), 1);
            let entry = &families[0];
            let recipe: Recipe = serde_json::from_value(entry["source"]["recipe"].clone()).unwrap();
            recipe.validate().unwrap();
            assert_eq!(recipe.family, family);
            let fields = entry["fields"].as_object().unwrap();
            assert!(!fields.contains_key("profile.kind"));
            assert!(!fields.contains_key("id"));
            assert_eq!(
                fields.contains_key("appearance.stellar_color"),
                family != Family::Cloud
            );
            assert_eq!(
                fields.contains_key("appearance.stellar_color.0"),
                family != Family::Cloud
            );
            assert_eq!(fields.contains_key("shape.arms"), recipe.profile.is_none());
            assert_eq!(
                fields.contains_key("appearance.gas_color"),
                recipe.profile.is_none() || family == Family::Cloud
            );
            assert_eq!(entry["fields"]["motion.orbit_retrograde"]["default"], false);
            assert_eq!(
                entry["source"]["recipe"]["motion"]["orbit_retrograde"],
                false
            );
            assert_eq!(
                entry["fields"]["motion.orbit_inclination_radians"]["unit"],
                "radians"
            );
        }
    }

    #[test]
    fn example_plan_validates_with_typed_variations_and_reports_exact_export_size() {
        let authored = Plan::from_bytes(&serde_json::to_vec(&plan_example()).unwrap())
            .unwrap()
            .generate()
            .unwrap();
        let report = validate_authored_plan(&authored).unwrap();
        assert_eq!(report["valid"], true);
        assert_eq!(report["formation_count"], 1008);
        assert_eq!(
            report["serialized_bytes"],
            authored.field.to_bytes().unwrap().len()
        );
        assert_eq!(
            report["families"].as_array().unwrap().len(),
            SUPPORTED_FAMILIES.len()
        );
        assert_eq!(
            report["families"][0],
            json!({"family": "spiral", "count": 160})
        );
        let first = &authored.field.formations[..160];
        assert!(first.iter().any(|recipe| recipe.motion.orbit_retrograde));
        assert!(first.iter().any(|recipe| !recipe.motion.orbit_retrograde));
        assert!(
            first
                .iter()
                .any(|recipe| recipe.shape.winding == Winding::Logarithmic)
        );
        assert!(
            first
                .iter()
                .any(|recipe| recipe.shape.winding == Winding::VariablePitch)
        );
    }

    #[test]
    fn generated_review_reopens_the_studio_with_the_authored_formation() {
        let authored = Plan::from_bytes(&serde_json::to_vec(&plan_example()).unwrap())
            .unwrap()
            .generate()
            .unwrap();
        let study = &authored.field.formations[0];
        let folder = std::env::temp_dir().join(format!(
            "PixShell formation review test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let manifest = review(&folder, &authored.field, &[study]).unwrap();
        let formation = &manifest["formations"][0];
        let inspection = folder.join(formation["inspection"].as_str().unwrap());
        let (loaded, settings) = load_inspection(&inspection).unwrap();
        assert_eq!(&loaded, study);
        assert_eq!(settings.seconds, f64::from(study.motion.fade_in_seconds));
        assert_eq!(settings.resolution, 160);
        let png = png::Decoder::new(std::io::BufReader::new(
            File::open(folder.join(formation["image"].as_str().unwrap())).unwrap(),
        ))
        .read_info()
        .unwrap();
        assert_eq!((png.info().width, png.info().height), (1920, 1080));
        drop(png);
        assert!(review(&folder, &authored.field, &[study]).is_err());
        clean_baseline(inspection.parent().unwrap());
        fs::remove_file(folder.join("Review.json")).unwrap();
        fs::remove_dir(folder).unwrap();
    }
}
