use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use pixshell_formation::batch::Batch;
use pixshell_formation::{
    CloudShape, DeepField, Family, Profile, Recipe, Winding, catalog::CatalogEntry,
};

pub(crate) const SEED_STUDIES: usize = 16;
pub(crate) const SOLAR_RADIUS_LIGHT_YEARS: f32 = 7.353_56e-8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Panel {
    Shape,
    Light,
    Motion,
}

impl Panel {
    pub(crate) fn fields(self, family: Family) -> &'static [Field] {
        use Field::*;
        match self {
            Self::Shape if family == pixshell_formation::Family::Star => &[
                Family,
                StellarPreset,
                EffectiveTemperature,
                LimbDarkening,
                Granulation,
                Activity,
                Scale,
            ],
            Self::Shape if family == pixshell_formation::Family::Elliptical => {
                &[Family, AxisRatio, Thickness, Sersic, EffectiveRadius, Scale]
            }
            Self::Shape if family == pixshell_formation::Family::GlobularCluster => &[
                Family,
                ClusterCount,
                CoreRadius,
                OuterRadius,
                GiantFraction,
                Temperature,
                Scale,
            ],
            Self::Shape if family == pixshell_formation::Family::Cloud => &[
                Family,
                CloudShape,
                CloudAxisRatio,
                CloudCavity,
                CloudThickness,
                CloudStructure,
                Scale,
            ],
            Self::Shape => &[
                Family, Winding, Arms, Pitch, ArmWidth, DiskHeight, Bulge, Warp, Asymmetry, Scale,
            ],
            Self::Light if family == pixshell_formation::Family::Elliptical => {
                &[StellarColor, StellarLight, Dust]
            }
            Self::Light if family == pixshell_formation::Family::GlobularCluster => {
                &[StellarColor, YoungColor, StellarLight]
            }
            Self::Light if family == pixshell_formation::Family::Star => &[PhotosphericLight],
            Self::Light if family == pixshell_formation::Family::Cloud => {
                &[GasColor, GasLight, CloudColor, CloudLight, Dust]
            }
            Self::Light => &[
                StellarColor,
                YoungColor,
                GasColor,
                StellarLight,
                ArmLight,
                GasLight,
                Dust,
            ],
            Self::Motion => &[
                Spin,
                OrbitPeriod,
                OrbitRadius,
                OrbitDirection,
                OrbitAxisRatio,
                OrbitTilt,
                OrbitHeading,
                Phase,
                Duration,
                FadeIn,
                FadeOut,
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Id,
    Seed,
    Family,
    Winding,
    Arms,
    Pitch,
    ArmWidth,
    DiskHeight,
    Bulge,
    Warp,
    Asymmetry,
    Scale,
    StellarColor,
    YoungColor,
    GasColor,
    StellarLight,
    ArmLight,
    GasLight,
    Dust,
    Spin,
    OrbitPeriod,
    OrbitRadius,
    OrbitDirection,
    OrbitAxisRatio,
    OrbitTilt,
    OrbitHeading,
    Phase,
    Duration,
    FadeIn,
    FadeOut,
    AxisRatio,
    Thickness,
    Sersic,
    EffectiveRadius,
    ClusterCount,
    CoreRadius,
    OuterRadius,
    GiantFraction,
    Temperature,
    StellarPreset,
    EffectiveTemperature,
    LimbDarkening,
    Granulation,
    Activity,
    PhotosphericLight,
    CloudShape,
    CloudAxisRatio,
    CloudCavity,
    CloudThickness,
    CloudStructure,
    CloudColor,
    CloudLight,
}

impl Field {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Id => "Identifier",
            Self::Seed => "Seed",
            Self::Family => "Formation",
            Self::Winding => "Arm equation",
            Self::Arms => "Spiral arms",
            Self::Pitch => "Pitch (degrees)",
            Self::ArmWidth => "Arm width",
            Self::DiskHeight => "Disk height",
            Self::Bulge => "Bulge radius",
            Self::Warp => "Disk warp",
            Self::Asymmetry => "Arm asymmetry",
            Self::Scale => "Radius (light-years)",
            Self::StellarColor => "Older stars RGB",
            Self::YoungColor => "Young stars RGB",
            Self::GasColor => "Gas RGB",
            Self::StellarLight => "Older starlight",
            Self::ArmLight => "Arm starlight",
            Self::GasLight => "Gas emission",
            Self::Dust => "Dust extinction",
            Self::Spin => "Spin (rad/s)",
            Self::OrbitPeriod => "Orbit period (s)",
            Self::OrbitRadius => "Orbit radius (ly)",
            Self::OrbitDirection => "Orbit direction",
            Self::OrbitAxisRatio => "Orbit axis ratio",
            Self::OrbitTilt => "Orbit tilt (degrees)",
            Self::OrbitHeading => "Orbit heading (degrees)",
            Self::Phase => "Phase (radians)",
            Self::Duration => "Duration (s)",
            Self::FadeIn => "Fade in (s)",
            Self::FadeOut => "Fade out (s)",
            Self::AxisRatio => "Axis ratio",
            Self::Thickness => "Thickness",
            Self::Sersic => "Sérsic index",
            Self::EffectiveRadius => "Effective radius",
            Self::ClusterCount => "Stellar anchors",
            Self::CoreRadius => "Core radius",
            Self::OuterRadius => "Outer radius",
            Self::GiantFraction => "Giant fraction",
            Self::Temperature => "Temperature scale",
            Self::StellarPreset => "Stellar preset",
            Self::EffectiveTemperature => "Temperature (K)",
            Self::LimbDarkening => "Limb darkening",
            Self::Granulation => "Granulation",
            Self::Activity => "Active regions",
            Self::PhotosphericLight => "Photospheric light",
            Self::CloudShape => "Cloud shape",
            Self::CloudAxisRatio => "Cloud axis ratio",
            Self::CloudCavity => "Cavity radius",
            Self::CloudThickness => "Shell thickness",
            Self::CloudStructure => "Density structure",
            Self::CloudColor => "Secondary emission RGB",
            Self::CloudLight => "Secondary emission",
        }
    }

    pub(crate) fn display(self, recipe: &Recipe) -> String {
        match self {
            Self::Id => recipe.id.clone(),
            Self::Seed => format!("{:016x}", recipe.seed),
            Self::Family => match recipe.family {
                Family::Spiral => "Spiral",
                Family::BarredSpiral => "Barred spiral",
                Family::Elliptical => "Elliptical",
                Family::GlobularCluster => "Globular cluster",
                Family::Star => "Star",
                Family::Cloud => "Gas and dust cloud",
            }
            .into(),
            Self::Winding => match recipe.shape.winding {
                Winding::Logarithmic => "Logarithmic",
                Winding::VariablePitch => "Variable pitch",
            }
            .into(),
            Self::Arms => recipe.shape.arms.to_string(),
            Self::OrbitDirection => if recipe.motion.orbit_retrograde {
                "Retrograde"
            } else {
                "Prograde"
            }
            .into(),
            Self::OrbitTilt => number(recipe.motion.orbit_inclination_radians.to_degrees()),
            Self::OrbitHeading => number(recipe.motion.orbit_ascending_node_radians.to_degrees()),
            Self::StellarPreset => StellarPreset::of(recipe)
                .map_or("Custom", StellarPreset::name)
                .into(),
            Self::Scale if recipe.family == Family::Star => {
                format!("{:.8e}", recipe.scale_light_years)
            }
            field if field.profile() => field.profile_value(recipe).unwrap_or_default(),
            _ => self.color(recipe).map_or_else(
                || number(*self.number(recipe)),
                |[r, g, b]| format!("{}, {}, {}", number(r), number(g), number(b)),
            ),
        }
    }

    pub(crate) fn toggle(self, recipe: &mut Recipe) -> bool {
        match self {
            Self::Family => {
                let id = recipe.id.clone();
                let seed = recipe.seed;
                let mut next = match recipe.family {
                    Family::Spiral => Recipe::barred_spiral(id, seed),
                    Family::BarredSpiral => Recipe::elliptical(id, seed),
                    Family::Elliptical => Recipe::globular_cluster(id, seed),
                    Family::GlobularCluster => Recipe::star(id, seed),
                    Family::Star => Recipe::cloud(id, seed),
                    Family::Cloud => Recipe::spiral(id, seed),
                };
                next.motion = recipe.motion.clone();
                *recipe = next;
            }
            Self::Winding => {
                recipe.shape.winding = match recipe.shape.winding {
                    Winding::Logarithmic => Winding::VariablePitch,
                    Winding::VariablePitch => Winding::Logarithmic,
                };
            }
            Self::OrbitDirection => {
                recipe.motion.orbit_retrograde = !recipe.motion.orbit_retrograde
            }
            Self::CloudShape => {
                let Some(Profile::Cloud { shape, .. }) = &mut recipe.profile else {
                    return false;
                };
                let index = CloudShape::ALL
                    .iter()
                    .position(|sample| sample == shape)
                    .unwrap_or(0);
                *shape = CloudShape::ALL[(index + 1) % CloudShape::ALL.len()];
            }
            Self::StellarPreset if recipe.family == Family::Star => {
                StellarPreset::of(recipe)
                    .map_or(StellarPreset::CoolDwarf, StellarPreset::next)
                    .apply(recipe);
            }
            _ => return false,
        }
        true
    }

    pub(crate) const fn is_choice(self) -> bool {
        matches!(
            self,
            Self::Family
                | Self::Winding
                | Self::StellarPreset
                | Self::OrbitDirection
                | Self::CloudShape
        )
    }

    fn color(self, recipe: &Recipe) -> Option<[f32; 3]> {
        match self {
            Self::StellarColor => Some(recipe.appearance.stellar_color),
            Self::YoungColor | Self::CloudColor => Some(recipe.appearance.young_color),
            Self::GasColor => Some(recipe.appearance.gas_color),
            _ => None,
        }
    }

    fn number(self, recipe: &Recipe) -> &f32 {
        match self {
            Self::Pitch => &recipe.shape.pitch_degrees,
            Self::ArmWidth => &recipe.shape.arm_width,
            Self::DiskHeight => &recipe.shape.disk_height,
            Self::Bulge => &recipe.shape.bulge_radius,
            Self::Warp => &recipe.shape.warp,
            Self::Asymmetry => &recipe.shape.asymmetry,
            Self::Scale => &recipe.scale_light_years,
            Self::StellarLight | Self::PhotosphericLight => &recipe.appearance.stellar_light,
            Self::ArmLight | Self::CloudLight => &recipe.appearance.arm_light,
            Self::GasLight => &recipe.appearance.gas_light,
            Self::Dust => &recipe.appearance.dust_density,
            Self::Spin => &recipe.motion.rotation_radians_per_second,
            Self::OrbitPeriod => &recipe.motion.orbit_period_seconds,
            Self::OrbitRadius => &recipe.motion.orbit_radius_light_years,
            Self::OrbitAxisRatio => &recipe.motion.orbit_axis_ratio,
            Self::Phase => &recipe.motion.phase_radians,
            Self::Duration => &recipe.motion.duration_seconds,
            Self::FadeIn => &recipe.motion.fade_in_seconds,
            Self::FadeOut => &recipe.motion.fade_out_seconds,
            _ => unreachable!("Number fields are selected by field type"),
        }
    }

    fn profile(self) -> bool {
        matches!(
            self,
            Self::AxisRatio
                | Self::Thickness
                | Self::Sersic
                | Self::EffectiveRadius
                | Self::ClusterCount
                | Self::CoreRadius
                | Self::OuterRadius
                | Self::GiantFraction
                | Self::Temperature
                | Self::EffectiveTemperature
                | Self::LimbDarkening
                | Self::Granulation
                | Self::Activity
                | Self::CloudShape
                | Self::CloudAxisRatio
                | Self::CloudCavity
                | Self::CloudThickness
                | Self::CloudStructure
        )
    }

    fn profile_value(self, recipe: &Recipe) -> Option<String> {
        match (self, recipe.profile.as_ref()?) {
            (Self::AxisRatio, Profile::Elliptical { axis_ratio, .. }) => Some(number(*axis_ratio)),
            (Self::Thickness, Profile::Elliptical { thickness, .. }) => Some(number(*thickness)),
            (Self::Sersic, Profile::Elliptical { sersic_index, .. }) => Some(number(*sersic_index)),
            (
                Self::EffectiveRadius,
                Profile::Elliptical {
                    effective_radius, ..
                },
            ) => Some(number(*effective_radius)),
            (Self::ClusterCount, Profile::GlobularCluster { stars, .. }) => Some(stars.to_string()),
            (Self::CoreRadius, Profile::GlobularCluster { core_radius, .. }) => {
                Some(number(*core_radius))
            }
            (Self::OuterRadius, Profile::GlobularCluster { outer_radius, .. }) => {
                Some(number(*outer_radius))
            }
            (Self::GiantFraction, Profile::GlobularCluster { giant_fraction, .. }) => {
                Some(number(*giant_fraction))
            }
            (
                Self::Temperature,
                Profile::GlobularCluster {
                    temperature_scale, ..
                },
            ) => Some(number(*temperature_scale)),
            (
                Self::EffectiveTemperature,
                Profile::Star {
                    temperature_kelvin, ..
                },
            ) => Some(number(*temperature_kelvin)),
            (Self::LimbDarkening, Profile::Star { limb_darkening, .. }) => {
                Some(number(*limb_darkening))
            }
            (Self::Granulation, Profile::Star { granulation, .. }) => Some(number(*granulation)),
            (Self::Activity, Profile::Star { activity, .. }) => Some(number(*activity)),
            (Self::CloudShape, Profile::Cloud { shape, .. }) => Some(shape.label().into()),
            (Self::CloudAxisRatio, Profile::Cloud { axis_ratio, .. }) => Some(number(*axis_ratio)),
            (Self::CloudCavity, Profile::Cloud { cavity, .. }) => Some(number(*cavity)),
            (Self::CloudThickness, Profile::Cloud { thickness, .. }) => Some(number(*thickness)),
            (Self::CloudStructure, Profile::Cloud { structure, .. }) => Some(number(*structure)),
            _ => None,
        }
    }

    fn set_profile(self, recipe: &mut Recipe, input: &str) -> Result<(), String> {
        let profile = recipe
            .profile
            .as_mut()
            .ok_or("This formation has no profile parameters.")?;
        match (self, profile) {
            (Self::AxisRatio, Profile::Elliptical { axis_ratio, .. }) => {
                *axis_ratio = scalar(input)?
            }
            (Self::Thickness, Profile::Elliptical { thickness, .. }) => *thickness = scalar(input)?,
            (Self::Sersic, Profile::Elliptical { sersic_index, .. }) => {
                *sersic_index = scalar(input)?
            }
            (
                Self::EffectiveRadius,
                Profile::Elliptical {
                    effective_radius, ..
                },
            ) => *effective_radius = scalar(input)?,
            (Self::ClusterCount, Profile::GlobularCluster { stars, .. }) => {
                *stars = input
                    .parse()
                    .map_err(|_| "Enter a whole stellar anchor count.")?;
            }
            (Self::CoreRadius, Profile::GlobularCluster { core_radius, .. }) => {
                *core_radius = scalar(input)?
            }
            (Self::OuterRadius, Profile::GlobularCluster { outer_radius, .. }) => {
                *outer_radius = scalar(input)?
            }
            (Self::GiantFraction, Profile::GlobularCluster { giant_fraction, .. }) => {
                *giant_fraction = scalar(input)?
            }
            (
                Self::Temperature,
                Profile::GlobularCluster {
                    temperature_scale, ..
                },
            ) => *temperature_scale = scalar(input)?,
            (
                Self::EffectiveTemperature,
                Profile::Star {
                    temperature_kelvin, ..
                },
            ) => *temperature_kelvin = scalar(input)?,
            (Self::LimbDarkening, Profile::Star { limb_darkening, .. }) => {
                *limb_darkening = scalar(input)?
            }
            (Self::Granulation, Profile::Star { granulation, .. }) => *granulation = scalar(input)?,
            (Self::Activity, Profile::Star { activity, .. }) => *activity = scalar(input)?,
            (Self::CloudAxisRatio, Profile::Cloud { axis_ratio, .. }) => {
                *axis_ratio = scalar(input)?
            }
            (Self::CloudCavity, Profile::Cloud { cavity, .. }) => *cavity = scalar(input)?,
            (Self::CloudThickness, Profile::Cloud { thickness, .. }) => *thickness = scalar(input)?,
            (Self::CloudStructure, Profile::Cloud { structure, .. }) => *structure = scalar(input)?,
            _ => return Err("The parameter belongs to a different formation family.".into()),
        }
        Ok(())
    }

    pub(crate) fn set(self, recipe: &mut Recipe, input: &str) -> Result<(), String> {
        let input = input.trim();
        match self {
            Self::Id => recipe.id = input.to_owned(),
            Self::Seed => {
                recipe.seed = u64::from_str_radix(input.trim_start_matches("0x"), 16)
                    .map_err(|_| "A seed uses up to 16 hexadecimal digits.".to_owned())?;
            }
            Self::Family
            | Self::Winding
            | Self::StellarPreset
            | Self::OrbitDirection
            | Self::CloudShape => {
                return Err("Use the selector to change this option.".into());
            }
            Self::Arms => {
                recipe.shape.arms = input.parse().map_err(|_| "Enter a whole arm count.")?;
            }
            Self::StellarColor => recipe.appearance.stellar_color = color(input)?,
            Self::YoungColor | Self::CloudColor => recipe.appearance.young_color = color(input)?,
            Self::GasColor => recipe.appearance.gas_color = color(input)?,
            Self::Pitch => recipe.shape.pitch_degrees = scalar(input)?,
            Self::ArmWidth => recipe.shape.arm_width = scalar(input)?,
            Self::DiskHeight => recipe.shape.disk_height = scalar(input)?,
            Self::Bulge => recipe.shape.bulge_radius = scalar(input)?,
            Self::Warp => recipe.shape.warp = scalar(input)?,
            Self::Asymmetry => recipe.shape.asymmetry = scalar(input)?,
            Self::Scale => recipe.scale_light_years = scalar(input)?,
            Self::StellarLight | Self::PhotosphericLight => {
                recipe.appearance.stellar_light = scalar(input)?
            }
            Self::ArmLight | Self::CloudLight => recipe.appearance.arm_light = scalar(input)?,
            Self::GasLight => recipe.appearance.gas_light = scalar(input)?,
            Self::Dust => recipe.appearance.dust_density = scalar(input)?,
            Self::Spin => recipe.motion.rotation_radians_per_second = scalar(input)?,
            Self::OrbitPeriod => recipe.motion.orbit_period_seconds = scalar(input)?,
            Self::OrbitRadius => recipe.motion.orbit_radius_light_years = scalar(input)?,
            Self::OrbitAxisRatio => recipe.motion.orbit_axis_ratio = scalar(input)?,
            Self::OrbitTilt => {
                recipe.motion.orbit_inclination_radians = scalar(input)?.to_radians()
            }
            Self::OrbitHeading => {
                recipe.motion.orbit_ascending_node_radians = scalar(input)?.to_radians()
            }
            Self::Phase => recipe.motion.phase_radians = scalar(input)?,
            Self::Duration => recipe.motion.duration_seconds = scalar(input)?,
            Self::FadeIn => recipe.motion.fade_in_seconds = scalar(input)?,
            Self::FadeOut => recipe.motion.fade_out_seconds = scalar(input)?,
            field => return field.set_profile(recipe, input),
        }
        Ok(())
    }

    pub(crate) fn keyboard_hint(self) -> &'static str {
        match self {
            Self::Seed => "Enter 16 hexadecimal digits or fewer.",
            Self::Id => "Use lowercase letters, digits and hyphens.",
            Self::Scale => {
                "Enter a radius in light-years. Scientific notation such as 7.35e-8 is accepted."
            }
            Self::EffectiveTemperature => {
                "Enter the photosphere temperature between 2300 and 45000 kelvin."
            }
            Self::LimbDarkening | Self::Granulation | Self::Activity => {
                "Enter a value between zero and one."
            }
            Self::StellarColor | Self::YoungColor | Self::GasColor | Self::CloudColor => {
                "Enter three linear RGB values from 0 to 1, separated by commas."
            }
            Self::OrbitAxisRatio => {
                "Enter 1 for a circle or a value down to 0.1 for a narrower ellipse."
            }
            Self::OrbitTilt => {
                "Enter an angle from 0 to 180 degrees relative to the formation plane."
            }
            Self::OrbitHeading => {
                "Enter a heading from −360 to 360 degrees in the formation plane."
            }
            _ => "Enter the value. Press Enter to apply or Escape to cancel.",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StellarPreset {
    CoolDwarf,
    SunLike,
    HotBlue,
}

impl StellarPreset {
    const ALL: [Self; 3] = [Self::CoolDwarf, Self::SunLike, Self::HotBlue];

    fn name(self) -> &'static str {
        match self {
            Self::CoolDwarf => "Cool dwarf",
            Self::SunLike => "Sun-like",
            Self::HotBlue => "Hot blue",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::CoolDwarf => Self::SunLike,
            Self::SunLike => Self::HotBlue,
            Self::HotBlue => Self::CoolDwarf,
        }
    }

    fn of(recipe: &Recipe) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| {
            let (profile, radius) = preset.values();
            profile == recipe.profile && radius == recipe.scale_light_years
        })
    }

    fn values(self) -> (Option<Profile>, f32) {
        let [
            temperature_kelvin,
            limb_darkening,
            granulation,
            activity,
            radius,
        ] = match self {
            Self::CoolDwarf => [3_390.0, 0.79, 0.55, 0.36, SOLAR_RADIUS_LIGHT_YEARS * 0.32],
            Self::SunLike => {
                static DEFAULT: std::sync::OnceLock<(Option<Profile>, f32)> =
                    std::sync::OnceLock::new();
                return *DEFAULT.get_or_init(|| {
                    let model = Recipe::star("sun-like-preset", 0);
                    (model.profile, model.scale_light_years)
                });
            }
            Self::HotBlue => [18_500.0, 0.39, 0.44, 0.12, SOLAR_RADIUS_LIGHT_YEARS * 4.8],
        };
        (
            Some(Profile::Star {
                temperature_kelvin,
                limb_darkening,
                granulation,
                activity,
            }),
            radius,
        )
    }

    pub(crate) fn apply(self, recipe: &mut Recipe) {
        (recipe.profile, recipe.scale_light_years) = self.values();
    }
}

fn color(input: &str) -> Result<[f32; 3], String> {
    let values = input
        .split(',')
        .map(|component| scalar(component.trim()))
        .collect::<Result<Vec<_>, _>>()?;
    values
        .try_into()
        .map_err(|_| "Enter exactly three comma-separated linear RGB values.".into())
}

pub(crate) fn scalar(input: &str) -> Result<f32, String> {
    input
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| "Enter a finite decimal value.".into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BatchField {
    Count,
    Seed,
    Shape,
    Light,
    Motion,
}

impl BatchField {
    pub(crate) const ALL: [Self; 5] = [
        Self::Count,
        Self::Seed,
        Self::Shape,
        Self::Light,
        Self::Motion,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Count => "Variant count",
            Self::Seed => "Batch seed",
            Self::Shape => "Shape spread",
            Self::Light => "Light spread",
            Self::Motion => "Motion spread",
        }
    }

    pub(crate) fn display(self, batch: Batch) -> String {
        match self {
            Self::Count => batch.count.to_string(),
            Self::Seed => format!("{:016x}", batch.seed),
            Self::Shape => number(batch.shape),
            Self::Light => number(batch.light),
            Self::Motion => number(batch.motion),
        }
    }

    pub(crate) fn set(self, batch: &mut Batch, input: &str) -> Result<(), String> {
        let input = input.trim();
        let spread = |input| -> Result<f32, String> {
            let value = scalar(input)?;
            if (0.0..=1.0).contains(&value) {
                Ok(value)
            } else {
                Err("A spread must be between 0 and 1.".into())
            }
        };
        match self {
            Self::Count => {
                let count = input
                    .parse::<usize>()
                    .map_err(|_| "Enter a whole variant count.")?;
                let maximum = pixshell_formation::format::MAX_FORMATIONS;
                if !(1..=maximum).contains(&count) {
                    return Err(format!("Enter a variant count from 1 to {maximum}."));
                }
                batch.count = count;
            }
            Self::Seed => {
                batch.seed = u64::from_str_radix(input.trim_start_matches("0x"), 16)
                    .map_err(|_| "A seed uses up to 16 hexadecimal digits.".to_owned())?;
            }
            Self::Shape => batch.shape = spread(input)?,
            Self::Light => batch.light = spread(input)?,
            Self::Motion => batch.motion = spread(input)?,
        }
        Ok(())
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Count => "Enter how many formations to generate from the selected template.",
            Self::Seed => "Enter up to 16 hexadecimal digits to reproduce this variant set.",
            _ => "Enter a spread from 0 to 1. Zero preserves the authored settings.",
        }
    }
}

fn number(value: f32) -> String {
    value.to_string()
}

pub(crate) struct Project {
    pub(crate) pack: DeepField,
    pub(crate) path: Option<PathBuf>,
    pub(crate) selected: usize,
    pub(crate) dirty: bool,
    pub(crate) seed_index: usize,
    pub(crate) batch: Batch,
    base_seed: u64,
    last_removal: Option<(usize, Recipe)>,
}

impl Project {
    pub(crate) fn new() -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self::with_pack(
            pixshell_formation::curated::library()?,
            None,
        ))
    }

    pub(crate) fn open(path: PathBuf) -> Result<Self, Box<dyn std::error::Error>> {
        let pack = DeepField::load(&path)?;
        if pack.formations.is_empty() {
            return Err("This deep field has no formations to inspect.".into());
        }
        Ok(Self::with_pack(pack, Some(path)))
    }

    pub(crate) fn from_snapshot(recipe: Recipe) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self::with_pack(
            DeepField::new("Baseline study", vec![recipe])?,
            None,
        ))
    }

    pub(crate) fn from_plan(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let authored = pixshell_formation::author::Plan::load(path)?.generate()?;
        authored.field.to_bytes()?;
        Ok(Self::from_generated(authored.field))
    }

    pub(crate) fn from_generated(field: DeepField) -> Self {
        let mut project = Self::with_pack(field, None);
        project.dirty = true;
        project
    }

    fn with_pack(pack: DeepField, path: Option<PathBuf>) -> Self {
        let base_seed = pack.formations[0].seed;
        Self {
            pack,
            path,
            selected: 0,
            dirty: false,
            seed_index: 0,
            batch: Batch {
                seed: base_seed,
                ..Batch::default()
            },
            base_seed,
            last_removal: None,
        }
    }

    pub(crate) fn active(&self) -> &Recipe {
        &self.pack.formations[self.selected]
    }

    pub(crate) fn save(&mut self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        self.pack.save(path)?;
        self.path = Some(path.to_owned());
        self.dirty = false;
        Ok(())
    }

    pub(crate) fn replace(&mut self, recipe: Recipe) -> Result<(), String> {
        recipe.validate().map_err(|error| error.to_string())?;
        if self
            .pack
            .formations
            .iter()
            .enumerate()
            .any(|(index, other)| index != self.selected && other.id == recipe.id)
        {
            return Err(format!("The library already contains {}.", recipe.id));
        }
        if recipe != *self.active() {
            let seed_changed = recipe.seed != self.active().seed;
            self.pack.formations[self.selected] = recipe;
            if seed_changed {
                self.base_seed = self.active().seed;
                self.seed_index = 0;
            }
            self.dirty = true;
        }
        Ok(())
    }

    pub(crate) fn next(&mut self, offset: isize) {
        let count = self.pack.formations.len() as isize;
        self.selected = (self.selected as isize + offset).rem_euclid(count) as usize;
        self.base_seed = self.active().seed;
        self.seed_index = 0;
    }

    pub(crate) fn select(&mut self, number: usize) -> Result<(), String> {
        if number == 0 || number > self.pack.formations.len() {
            return Err(format!(
                "Enter a formation number from 1 to {}.",
                self.pack.formations.len()
            ));
        }
        self.selected = number - 1;
        self.next(0);
        Ok(())
    }

    pub(crate) fn scrub(&mut self, offset: isize) {
        self.seed_index =
            (self.seed_index as isize + offset).rem_euclid(SEED_STUDIES as isize) as usize;
        let seed = if self.seed_index == 0 {
            self.base_seed
        } else {
            seed_variant(self.base_seed, self.seed_index)
        };
        self.dirty |= self.active().seed != seed;
        self.pack.formations[self.selected].seed = seed;
    }

    pub(crate) fn add(&mut self, inherit: bool) -> Result<(), String> {
        let seed = RandomState::new().hash_one(SystemTime::now());
        let family = self.active().family;
        let prefix = match family {
            Family::Spiral => "spiral",
            Family::BarredSpiral => "barred-spiral",
            Family::Elliptical => "elliptical",
            Family::GlobularCluster => "globular-cluster",
            Family::Star => "star",
            Family::Cloud => "cloud",
        };
        let id = format!("{prefix}-{seed:016x}");
        let recipe = if inherit {
            let mut clone = self.active().clone();
            clone.id = id;
            clone
        } else {
            match family {
                Family::Spiral => Recipe::spiral(id, seed),
                Family::BarredSpiral => Recipe::barred_spiral(id, seed),
                Family::Elliptical => Recipe::elliptical(id, seed),
                Family::GlobularCluster => Recipe::globular_cluster(id, seed),
                Family::Star => Recipe::star(id, seed),
                Family::Cloud => Recipe::cloud(id, seed),
            }
        };
        self.add_recipe(recipe)
    }

    pub(crate) fn add_catalog_type(&mut self, entry: &CatalogEntry) -> Result<(), String> {
        let seed = RandomState::new().hash_one(SystemTime::now());
        let mut recipe = entry.recipe(seed);
        let stem = &entry.id[..entry.id.len().min(47)];
        recipe.id = format!("{}-{seed:016x}", stem.trim_end_matches('-'));
        self.add_recipe(recipe)
    }

    fn add_recipe(&mut self, recipe: Recipe) -> Result<(), String> {
        self.pack.formations.push(recipe);
        if let Err(error) = self.pack.validate() {
            self.pack.formations.pop();
            return Err(error.to_string());
        }
        self.selected = self.pack.formations.len() - 1;
        self.next(0);
        self.dirty = true;
        Ok(())
    }

    pub(crate) fn has_removal(&self) -> bool {
        self.last_removal.is_some()
    }

    pub(crate) fn generate_batch(&mut self) -> Result<usize, String> {
        let first = self.pack.formations.len();
        let available = pixshell_formation::format::MAX_FORMATIONS.saturating_sub(first);
        if self.batch.count > available {
            return Err(format!(
                "The library has room for {available} additional formations."
            ));
        }
        let batch = self
            .batch
            .generate(self.active())
            .map_err(|error| error.to_string())?;
        let count = batch.len();
        self.pack.formations.extend(batch);
        if let Err(error) = self.pack.validate() {
            self.pack.formations.truncate(first);
            return Err(error.to_string());
        }
        self.selected = first;
        self.next(0);
        self.dirty = true;
        Ok(count)
    }

    pub(crate) fn remove_or_undo(&mut self) -> Result<(), String> {
        if let Some((index, removed)) = self.last_removal.take() {
            if self
                .pack
                .formations
                .iter()
                .any(|entry| entry.id == removed.id)
            {
                self.last_removal = Some((index, removed));
                return Err(
                    "Restore the active formation's previous identifier before undoing.".into(),
                );
            }
            let index = index.min(self.pack.formations.len());
            self.pack.formations.insert(index, removed);
            if let Err(error) = self.pack.validate() {
                self.last_removal = Some((index, self.pack.formations.remove(index)));
                return Err(error.to_string());
            }
            self.selected = index;
        } else if self.pack.formations.len() > 1 {
            self.last_removal = Some((self.selected, self.pack.formations.remove(self.selected)));
            self.selected = self.selected.min(self.pack.formations.len() - 1);
        } else {
            return Err("Keep at least one formation in the library.".into());
        }
        self.next(0);
        self.dirty = true;
        Ok(())
    }
}

fn seed_variant(seed: u64, index: usize) -> u64 {
    let value = seed.wrapping_add((index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn seed_study_revisits_the_same_distinct_formations() {
        let mut project = Project::new().unwrap();
        let base = project.active().seed;
        let mut seen = BTreeSet::from([base]);
        for _ in 1..SEED_STUDIES {
            project.scrub(1);
            assert!(seen.insert(project.active().seed));
        }
        project.scrub(1);
        assert_eq!(project.active().seed, base);
    }

    #[test]
    fn an_invalid_shape_edit_preserves_the_saved_recipe() {
        let mut project = Project::new().unwrap();
        let mut invalid = project.active().clone();
        Field::Pitch.set(&mut invalid, "0").unwrap();
        assert!(project.replace(invalid).is_err());
        assert!(!project.dirty);
        assert!(
            Field::Pitch
                .set(&mut project.active().clone(), "nan")
                .is_err()
        );
    }

    #[test]
    fn batches_can_be_rebuilt_and_keep_the_library_consistent() {
        let mut project = Project::new().unwrap();
        let starting_count = project.pack.formations.len();
        assert_eq!(project.generate_batch().unwrap(), 16);
        assert_eq!(project.pack.formations.len(), starting_count + 16);
        let previous = project.pack.clone();
        project.select(1).unwrap();
        assert!(project.generate_batch().is_err());
        assert_eq!(project.pack, previous);
    }

    #[test]
    fn the_studio_opens_with_its_editable_presets() {
        let project = Project::new().unwrap();
        assert!(project.path.is_none() && !project.dirty);
        assert!(project.pack.formations.len() >= pixshell_formation::SUPPORTED_FAMILIES.len());
    }
}
