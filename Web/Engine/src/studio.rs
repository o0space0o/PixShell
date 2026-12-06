//! Browser access to the shared formation model and the isolated capture scene.

use std::cell::RefCell;
use std::sync::Arc;

use pixshell_formation::author::Plan;
use pixshell_formation::format::MAX_FILE_BYTES;
use pixshell_formation::volume::{Channels, View, Volume, formation_guides};
use pixshell_formation::{DeepField, Formation, Recipe, batch::Batch, compile, curated};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::formation_projection::{Placement, render_revision};
use crate::{ENGINE, Engine, MAX_AXIS, MAX_PIXELS};

const STUDIO_SAMPLES: usize = 96;

#[derive(Default)]
struct Bridge {
    input: Vec<u8>,
    output: Vec<u8>,
    preview: Vec<u8>,
    prepared: Option<Prepared>,
    capture: Option<Engine>,
}

thread_local! {
    static BRIDGE: RefCell<Bridge> = RefCell::new(Bridge::default());
}

struct Prepared {
    recipe: Recipe,
    model: Formation,
    channels: Channels,
    volume: Arc<Volume>,
}

#[derive(Deserialize)]
struct RecipeInput {
    recipe: Recipe,
}

#[derive(Deserialize)]
struct VariantInput {
    recipe: Recipe,
    count: usize,
    seed: String,
    shape: f32,
    light: f32,
    motion: f32,
}

#[derive(Deserialize)]
struct PreviewInput {
    recipe: Recipe,
    #[serde(default)]
    view: PreviewView,
    time: f64,
    width: u32,
    height: u32,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PreviewView {
    azimuth: f32,
    elevation: f32,
    distance: f32,
    exposure: f32,
    channels: PreviewChannel,
    bounds: bool,
    follow: bool,
}

impl Default for PreviewView {
    fn default() -> Self {
        Self {
            azimuth: 0.0,
            elevation: 90.0,
            distance: View::default().distance,
            exposure: 1.0,
            channels: PreviewChannel::Rendered,
            bounds: false,
            follow: true,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum PreviewChannel {
    Rendered,
    Stars,
    Gas,
    Dust,
    Skeleton,
}

impl PreviewChannel {
    fn sample(self) -> Channels {
        match self {
            Self::Rendered | Self::Skeleton => Channels::Composite,
            Self::Stars => Channels::Stars,
            Self::Gas => Channels::Gas,
            Self::Dust => Channels::Dust,
        }
    }
}

impl Bridge {
    fn reply(&mut self, result: Result<Value, String>) -> u32 {
        let (response, success) = match result {
            Ok(value) => (value, true),
            Err(error) => (Value::String(error), false),
        };
        self.output.clear();
        if serde_json::to_writer(&mut self.output, &response).is_err() {
            return 0;
        }
        u32::from(success)
    }

    fn run(&mut self, command: u32) -> Result<Value, String> {
        let payload = serde_json::from_slice::<Value>(&self.input).map_err(message)?;
        match command {
            0 => encode_field(curated::library().map_err(message)?),
            1 => encode_field(decode_field(
                payload.get("library").cloned().unwrap_or(payload),
            )?),
            2 => {
                let input: RecipeInput = serde_json::from_value(payload).map_err(message)?;
                input.recipe.validate().map_err(message)?;
                serde_json::to_value(input.recipe).map_err(message)
            }
            3 => {
                let input: VariantInput = serde_json::from_value(payload).map_err(message)?;
                let batch = Batch {
                    seed: parse_seed(&input.seed)?,
                    count: input.count,
                    shape: input.shape,
                    light: input.light,
                    motion: input.motion,
                };
                let recipes = batch.generate(&input.recipe).map_err(message)?;
                encode_field(DeepField::new("Generated variants", recipes).map_err(message)?)
            }
            4 => self.preview(serde_json::from_value(payload).map_err(message)?),
            5 => {
                let field = decode_field(payload["library"].clone())?;
                if field.formations.is_empty() {
                    return Err("The Deep Field library has no formations.".into());
                }
                let seed = field_seed(&payload)?;
                let summary = json!({
                    "name": field.name, "count": field.formations.len(), "seed": format!("{seed:016x}")
                });
                with_live(|engine| {
                    engine.use_field(field, seed);
                    Ok(summary)
                })
            }
            6 => {
                let seed = field_seed(&payload)?;
                with_live(|engine| {
                    engine.use_built_in(seed);
                    Ok(json!({ "name": null, "count": 0, "seed": format!("{seed:016x}") }))
                })
            }
            7 => {
                let size = dimensions(&payload)?;
                self.capture = Some(with_live(|engine| engine.capture_copy(size))?);
                Ok(frame(size))
            }
            8 => {
                let seconds = payload["seconds"]
                    .as_f64()
                    .ok_or("Choose a capture frame interval.")?;
                let capture = self
                    .capture
                    .as_mut()
                    .ok_or("Start a capture before drawing its frames.")?;
                capture.draw(seconds)?;
                Ok(frame(capture.presented))
            }
            9 => {
                self.capture = None;
                Ok(Value::Null)
            }
            10 => {
                let plan = Plan::from_bytes(&serde_json::to_vec(&payload).map_err(message)?)
                    .map_err(message)?;
                encode_field(plan.generate().map_err(message)?.field)
            }
            11 => with_live(|engine| {
                let journey = &engine.journey;
                let speed_label = if engine.field.is_some() || !journey.is_active() {
                    journey.relative_speed_label()
                } else {
                    journey.speed_label()
                };
                Ok(json!({
                    "speedLabel": speed_label,
                    "routeLabel": journey.style().label(),
                    "angleLabel": journey.view_angle().label(),
                    "travelOptimization": engine.travel_optimization,
                    "styleCount": crate::journey::RouteStyle::ALL.len(),
                    "angleCount": crate::journey::CameraAngle::ALL.len()
                }))
            }),
            12 => self.place(payload),
            13 => with_live(|engine| {
                engine.placement = None;
                Ok(Value::Null)
            }),
            14 if payload.get("first_flight").and_then(Value::as_bool) == Some(true) => {
                encode_field(pixshell_formation::catalog::library(true).map_err(message)?)
            }
            14 => match payload.get("id").and_then(Value::as_str) {
                Some(id) => {
                    let entry = pixshell_formation::catalog::get(id)
                        .ok_or("That formation type is unavailable.")?;
                    let seed =
                        parse_seed(payload["seed"].as_str().ok_or("Choose a formation seed.")?)?;
                    let mut recipe = entry.recipe(seed);
                    let stem = &entry.id[..entry.id.len().min(47)];
                    recipe.id = format!("{}-{seed:016x}", stem.trim_end_matches('-'));
                    recipe.validate().map_err(message)?;
                    serde_json::to_value(recipe).map_err(message)
                }
                None => {
                    serde_json::to_value(pixshell_formation::catalog::entries()).map_err(message)
                }
            },
            _ => Err("The requested Studio command is unsupported.".into()),
        }
    }

    fn place(&mut self, payload: Value) -> Result<Value, String> {
        #[derive(Deserialize)]
        struct PlacementInput {
            recipe: Recipe,
            #[serde(default)]
            time: f64,
        }
        let input: PlacementInput = serde_json::from_value(payload).map_err(message)?;
        if !(0.0..=f64::from(input.recipe.motion.duration_seconds)).contains(&input.time) {
            return Err("Choose a time within the placement timeline.".into());
        }
        let name = input.recipe.display_name();
        let volume = if let Some(prepared) = self.prepared.as_ref().filter(|prepared| {
            prepared.recipe == input.recipe && prepared.channels == Channels::Composite
        }) {
            Arc::clone(&prepared.volume)
        } else {
            Arc::new(
                Volume::build(&compile(&input.recipe).map_err(message)?, STUDIO_SAMPLES)
                    .map_err(message)?,
            )
        };
        with_live(|engine| {
            let mut placement =
                Placement::beside_route(input.recipe, volume, render_revision(), &engine.camera);
            placement.seconds = input.time;
            engine.placement = Some(placement);
            engine.journey.stop();
            engine.camera.stop_motion();
            engine.clear_keys();
            Ok(json!({"name": name}))
        })
    }

    fn preview(&mut self, input: PreviewInput) -> Result<Value, String> {
        let size = [input.width, input.height];
        let pixels = pixel_count(size)?;
        let requested = input.view;
        if !(-360.0..=360.0).contains(&requested.azimuth)
            || !(-90.0..=90.0).contains(&requested.elevation)
            || !(0.25..=20.0).contains(&requested.distance)
            || !(0.05..=8.0).contains(&requested.exposure)
            || !(0.0..=f64::from(input.recipe.motion.duration_seconds)).contains(&input.time)
        {
            return Err(
                "The inspection view or timeline value is outside its supported range.".into(),
            );
        }
        let channels = requested.channels.sample();
        if self
            .prepared
            .as_ref()
            .is_none_or(|prepared| prepared.recipe != input.recipe || prepared.channels != channels)
        {
            let model = compile(&input.recipe).map_err(message)?;
            let volume =
                Volume::build_channel(&model, STUDIO_SAMPLES, channels).map_err(message)?;
            self.prepared = Some(Prepared {
                recipe: input.recipe,
                model,
                channels,
                volume: Arc::new(volume),
            });
        }
        let prepared = self.prepared.as_ref().expect("prepared formation");
        let pose = prepared.recipe.motion.pose_at(input.time);
        let view = View {
            azimuth_radians: requested.azimuth.to_radians() - pose.rotation_radians,
            elevation_radians: requested.elevation.to_radians(),
            distance: requested.distance,
            center_offset: if requested.follow {
                [0.0; 3]
            } else {
                pose.orbit_offset_light_years
                    .map(|value| value / prepared.recipe.scale_light_years)
            },
            exposure: requested.exposure * pose.intensity.max(f32::MIN_POSITIVE),
            channels,
        };
        let bytes = pixels * 4;
        self.preview
            .try_reserve_exact(bytes.saturating_sub(self.preview.len()))
            .map_err(message)?;
        self.preview.resize(bytes, 0);
        if pose.intensity > 0.0 {
            prepared
                .volume
                .render_transparent(view, size, &mut self.preview)
                .map_err(message)?;
        } else {
            self.preview.fill(0);
        }
        let skeleton = matches!(requested.channels, PreviewChannel::Skeleton);
        formation_guides(
            &prepared.model,
            skeleton,
            requested.bounds,
            |position, color| {
                let Some([x, y]) = view.project(position, size) else {
                    return;
                };
                if x < 0.0 || x >= size[0] as f32 || y < 0.0 || y >= size[1] as f32 {
                    return;
                }
                let offset = (y as usize * size[0] as usize + x as usize) * 4;
                let pixel = &mut self.preview[offset..offset + 4];
                let opacity = f32::from(pixel[3]) / 255.0;
                for (target, tone) in pixel[..3].iter_mut().zip(color) {
                    *target = (f32::from(*target) * opacity + 95.0 * tone.sqrt()).min(255.0) as u8;
                }
                pixel[3] = 255;
            },
        );
        Ok(json!({ "width": size[0], "height": size[1], "spatialSamples": STUDIO_SAMPLES }))
    }
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn with_live<T>(operation: impl FnOnce(&mut Engine) -> Result<T, String>) -> Result<T, String> {
    ENGINE.with_borrow_mut(|engine| {
        operation(engine.as_mut().ok_or("The universe is not initialized.")?)
    })
}

fn frame([width, height]: [u32; 2]) -> Value {
    json!({ "width": width, "height": height })
}

fn dimensions(payload: &Value) -> Result<[u32; 2], String> {
    let read = |key: &str| {
        payload[key]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
    };
    let size = [read("width").unwrap_or(0), read("height").unwrap_or(0)];
    pixel_count(size)?;
    Ok(size)
}

fn pixel_count([width, height]: [u32; 2]) -> Result<usize, String> {
    if width == 0
        || height == 0
        || width > MAX_AXIS
        || height > MAX_AXIS
        || width * height > MAX_PIXELS
    {
        return Err("The requested image dimensions exceed the web rendering budget.".into());
    }
    Ok((width * height) as usize)
}

fn field_seed(payload: &Value) -> Result<u64, String> {
    parse_seed(payload["seed"].as_str().ok_or("Choose a universe seed.")?)
}

fn parse_seed(value: &str) -> Result<u64, String> {
    if value.len() != 16 {
        return Err("Enter a sixteen-digit hexadecimal seed.".into());
    }
    u64::from_str_radix(value, 16).map_err(|_| "Enter a sixteen-digit hexadecimal seed.".into())
}

fn decode_field(payload: Value) -> Result<DeepField, String> {
    match payload {
        Value::String(contents) => DeepField::from_bytes(contents.as_bytes()).map_err(message),
        value => {
            DeepField::from_bytes(&serde_json::to_vec(&value).map_err(message)?).map_err(message)
        }
    }
}

fn encode_field(field: DeepField) -> Result<Value, String> {
    serde_json::from_slice(&field.to_bytes().map_err(message)?).map_err(message)
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_request_buffer(length: usize) -> usize {
    BRIDGE.with_borrow_mut(|bridge| {
        if length == 0
            || length > MAX_FILE_BYTES * 2 + 1024
            || bridge
                .input
                .try_reserve_exact(length.saturating_sub(bridge.input.len()))
                .is_err()
        {
            return 0;
        }
        bridge.input.resize(length, 0);
        bridge.input.as_mut_ptr() as usize
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_request(command: u32) -> u32 {
    BRIDGE.with_borrow_mut(|bridge| {
        let result = bridge.run(command);
        bridge.input.clear();
        bridge.reply(result)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_init_field(seed_low: u32, seed_high: u32) -> u32 {
    let seed = u64::from(seed_low) | (u64::from(seed_high) << 32);
    BRIDGE.with_borrow_mut(|bridge| {
        let bytes = std::mem::take(&mut bridge.input);
        let result = DeepField::from_bytes(&bytes).map_err(message).and_then(|field| {
            if field.formations.is_empty() {
                return Err("The default Deep Field has no formations.".into());
            }
            let summary = json!({
                "name": field.name, "count": field.formations.len(), "seed": format!("{seed:016x}")
            });
            ENGINE.with_borrow_mut(|engine| *engine = Some(Engine::new(seed, Some(field))));
            Ok(summary)
        });
        bridge.reply(result)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_reply() -> usize {
    BRIDGE.with_borrow(|bridge| bridge.output.as_ptr() as usize)
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_reply_length() -> usize {
    BRIDGE.with_borrow(|bridge| bridge.output.len())
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_studio_pixels() -> usize {
    BRIDGE.with_borrow(|bridge| bridge.preview.as_ptr() as usize)
}

#[unsafe(no_mangle)]
pub extern "C" fn pixshell_capture_pixels() -> usize {
    BRIDGE.with_borrow(|bridge| {
        bridge
            .capture
            .as_ref()
            .map_or(0, |engine| engine.pixels.as_ptr() as usize)
    })
}
