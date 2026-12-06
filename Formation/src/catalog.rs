//! Astronomically referenced procedural formation studies.
//!
//! The entries model characteristic structures with editable recipes. Named
//! examples are procedural studies of observed morphology. The data sources
//! describe observations and classifications used to select the profiles:
//!
//! - [NASA galaxy types](https://science.nasa.gov/universe/galaxies/types/)
//! - [Hubble galaxy classification](https://science.nasa.gov/asset/hubble/the-hubble-tuning-fork-classification-of-galaxies/)
//! - [Shapley and Sawyer’s globular concentration classes](https://scixplorer.org/abs/1927BHarO.849...11S/abstract)
//! - [OpenStax stellar temperatures and radii](https://openstax.org/books/astronomy/pages/18-4-the-h-r-diagram)
//! - [OpenStax white dwarf radii](https://openstax.org/books/astronomy/pages/23-1-the-death-of-low-mass-stars)
//! - [NASA stellar evolution](https://science.nasa.gov/universe/stars/types/)
//! - [Hubble nebulae](https://science.nasa.gov/mission/hubble/science/universe-uncovered/hubble-nebulae/)
//! - [Chandra supernova remnant structures](https://imagine.gsfc.nasa.gov/science/objects/supernova_remnants.html)
//! - [Hubble protostellar outflows](https://science.nasa.gov/asset/hubble/signatures-of-star-birth/)

use serde::Serialize;

use crate::{
    CloudShape, DeepField, Family, FormatError, Profile, Recipe, SOLAR_RADIUS_LIGHT_YEARS, Shape,
};

/// One named study in the formation catalog. Serializing it gives descriptive
/// metadata. Call `recipe` to obtain the independent, editable formation.
#[derive(Debug, Serialize)]
pub struct CatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub subcategory: &'static str,
    pub description: &'static str,
    #[serde(skip)]
    radius_light_years: f32,
    #[serde(skip)]
    study: Study,
}

#[derive(Debug)]
enum Study {
    Spiral(Shape, DiskLight),
    BarredSpiral(Shape, DiskLight),
    Elliptical(Profile),
    GlobularCluster(Profile),
    Star(Profile),
    Cloud(Profile, CloudLight),
}

impl CatalogEntry {
    pub fn family(&self) -> Family {
        match self.study {
            Study::Spiral(..) => Family::Spiral,
            Study::BarredSpiral(..) => Family::BarredSpiral,
            Study::Elliptical(_) => Family::Elliptical,
            Study::GlobularCluster(_) => Family::GlobularCluster,
            Study::Star(_) => Family::Star,
            Study::Cloud(..) => Family::Cloud,
        }
    }

    /// Derive the reference seed from the stable ID so inserting or reordering
    /// catalog entries cannot alter a user's existing studies.
    pub fn default_seed(&self) -> u64 {
        self.id.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }

    pub fn recipe(&self, seed: u64) -> Recipe {
        let mut recipe = match self.family() {
            Family::Spiral => Recipe::spiral(self.id, seed),
            Family::BarredSpiral => Recipe::barred_spiral(self.id, seed),
            Family::Elliptical => Recipe::elliptical(self.id, seed),
            Family::GlobularCluster => Recipe::globular_cluster(self.id, seed),
            Family::Star => Recipe::star(self.id, seed),
            Family::Cloud => Recipe::cloud(self.id, seed),
        };
        recipe.scale_light_years = self.radius_light_years;
        match &self.study {
            Study::Spiral(shape, light) | Study::BarredSpiral(shape, light) => {
                recipe.shape = shape.clone();
                light.apply(&mut recipe);
            }
            Study::Elliptical(profile) | Study::GlobularCluster(profile) | Study::Star(profile) => {
                recipe.profile = Some(*profile);
            }
            Study::Cloud(profile, light) => {
                recipe.profile = Some(*profile);
                light.apply(&mut recipe);
            }
        }
        recipe
    }
}

pub fn entries() -> &'static [CatalogEntry] {
    ENTRIES
}

pub fn get(id: &str) -> Option<&'static CatalogEntry> {
    ENTRIES.iter().find(|entry| entry.id == id)
}

pub fn library(first_flight: bool) -> Result<DeepField, FormatError> {
    let (name, studies) = if first_flight {
        (
            "First 40 formation types",
            FIRST_FLIGHT_TYPES
                .iter()
                .map(|id| get(id).expect("A first-flight type is registered"))
                .collect::<Vec<_>>(),
        )
    } else {
        ("PixShell formation catalog", entries().iter().collect())
    };
    DeepField::new(
        name,
        studies
            .into_iter()
            .map(|entry| entry.recipe(entry.default_seed()))
            .collect(),
    )
}

/// Curated for the first local review. Catalog entries outside this selection
/// remain available as individual studies.
pub const FIRST_FLIGHT_TYPES: &[&str] = &[
    "grand-design-spiral",
    "barred-spiral-sbc",
    "elliptical-e0",
    "globular-class-i",
    "star-g2-v",
    "orion-nebula",
    "spiral-sa",
    "star-o5-v",
    "eagle-pillars",
    "rosette-nebula",
    "globular-class-iv",
    "pleiades-reflection-nebula",
    "spiral-sc",
    "star-b5-v",
    "ngc-1999-reflection-nebula",
    "flocculent-spiral",
    "star-a0-v",
    "barnard-68-globule",
    "warped-spiral",
    "globular-class-viii",
    "helix-nebula",
    "magellanic-spiral",
    "star-m6-v",
    "ring-nebula",
    "anemic-spiral",
    "star-k0-iii",
    "butterfly-nebula-ngc6302",
    "barred-spiral-sba",
    "mira-variable-photosphere",
    "cats-eye-nebula",
    "elliptical-e7",
    "globular-class-xii",
    "ngc5189-planetary-nebula",
    "star-m2-iab",
    "crab-nebula-remnant",
    "cygnus-loop-remnant",
    "white-dwarf-da",
    "tycho-remnant",
    "herbig-haro-34",
    "mira-bow-shock",
];

#[derive(Clone, Copy, Debug)]
enum DiskLight {
    Quiescent,
    Regular,
    StarForming,
    Dusty,
}

impl DiskLight {
    fn apply(self, recipe: &mut Recipe) {
        let appearance = &mut recipe.appearance;
        match self {
            Self::Quiescent => {
                appearance.stellar_color = [1.0, 0.77, 0.54];
                appearance.stellar_light = 1.65;
                appearance.arm_light = 0.64;
                appearance.gas_light = 0.23;
                appearance.dust_density = 7.5;
            }
            Self::Regular => {}
            Self::StarForming => {
                appearance.young_color = [0.47, 0.72, 1.0];
                appearance.arm_light = 3.9;
                appearance.gas_light = 4.7;
                appearance.dust_density = 26.0;
            }
            Self::Dusty => {
                appearance.stellar_color = [1.0, 0.71, 0.48];
                appearance.arm_light = 2.7;
                appearance.gas_light = 3.0;
                appearance.dust_density = 38.0;
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum CloudLight {
    Hydrogen,
    IonizedMix,
    Oxygen,
    Dust,
    Reflection,
    Shock,
    Synchrotron,
    StellarWind,
}

impl CloudLight {
    fn apply(self, recipe: &mut Recipe) {
        // Linear color at an illustrative exposure. Dust profiles keep a
        // faint illuminated edge so their structure can be inspected.
        let (gas, rim, glow, scattered, dust) = match self {
            Self::Hydrogen => ([1.0, 0.25, 0.39], [0.38, 0.60, 1.0], 3.6, 0.35, 29.0),
            Self::IonizedMix => ([0.76, 0.50, 0.71], [0.35, 0.76, 1.0], 4.0, 0.52, 18.0),
            Self::Oxygen => ([0.25, 0.79, 0.95], [1.0, 0.36, 0.28], 3.2, 0.46, 13.0),
            Self::Dust => ([0.47, 0.27, 0.16], [1.0, 0.72, 0.48], 0.072, 0.19, 57.0),
            Self::Reflection => ([0.24, 0.48, 0.93], [0.56, 0.72, 1.0], 0.48, 1.8, 24.0),
            Self::Shock => ([1.0, 0.34, 0.24], [0.35, 0.69, 0.94], 4.4, 0.56, 11.0),
            Self::Synchrotron => ([0.38, 0.58, 0.96], [1.0, 0.44, 0.24], 2.25, 0.79, 9.0),
            Self::StellarWind => ([0.68, 0.31, 0.38], [0.53, 0.79, 0.90], 1.5, 0.75, 35.0),
        };
        let appearance = &mut recipe.appearance;
        appearance.gas_color = gas;
        appearance.young_color = rim;
        appearance.stellar_color = rim;
        appearance.gas_light = glow;
        appearance.stellar_light = scattered;
        appearance.arm_light = scattered;
        appearance.dust_density = dust;
    }
}

const GALAXIES: &str = "Galaxies";
const CLUSTERS: &str = "Star clusters";
const STARS: &str = "Stars";
const CLOUDS: &str = "Nebulae and clouds";

const fn disk(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    radius_light_years: f32,
    shape: Shape,
    light: DiskLight,
    barred: bool,
) -> CatalogEntry {
    let (subcategory, study) = if barred {
        ("Barred spiral galaxies", Study::BarredSpiral(shape, light))
    } else {
        ("Spiral galaxies", Study::Spiral(shape, light))
    };
    CatalogEntry {
        id,
        name,
        category: GALAXIES,
        subcategory,
        description,
        radius_light_years,
        study,
    }
}

const fn elliptical(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    radius_light_years: f32,
    profile: Profile,
) -> CatalogEntry {
    CatalogEntry {
        id,
        name,
        category: GALAXIES,
        subcategory: "Elliptical galaxies",
        description,
        radius_light_years,
        study: Study::Elliptical(profile),
    }
}

const fn cluster(
    id: &'static str,
    name: &'static str,
    description: &'static str,
    radius_light_years: f32,
    profile: Profile,
) -> CatalogEntry {
    CatalogEntry {
        id,
        name,
        category: CLUSTERS,
        subcategory: "Globular concentration classes",
        description,
        radius_light_years,
        study: Study::GlobularCluster(profile),
    }
}

const fn star(
    subcategory: &'static str,
    id: &'static str,
    name: &'static str,
    description: &'static str,
    radius_solar: f32,
    profile: Profile,
) -> CatalogEntry {
    CatalogEntry {
        id,
        name,
        category: STARS,
        subcategory,
        description,
        radius_light_years: radius_solar * SOLAR_RADIUS_LIGHT_YEARS,
        study: Study::Star(profile),
    }
}

const fn cloud(
    subcategory: &'static str,
    id: &'static str,
    name: &'static str,
    description: &'static str,
    radius_light_years: f32,
    profile: Profile,
    light: CloudLight,
) -> CatalogEntry {
    CatalogEntry {
        id,
        name,
        category: CLOUDS,
        subcategory,
        description,
        radius_light_years,
        study: Study::Cloud(profile, light),
    }
}

const MAIN_SEQUENCE: &str = "Main-sequence stars";
const GIANTS: &str = "Subgiants and giants";
const SUPERGIANTS: &str = "Supergiants";
const DEGENERATE: &str = "White dwarfs";
const EMISSION: &str = "Emission nebulae";
const REFLECTION: &str = "Reflection nebulae";
const DARK: &str = "Dark molecular clouds";
const PLANETARY: &str = "Planetary nebulae";
const REMNANTS: &str = "Supernova remnants";
const OUTFLOWS: &str = "Stellar winds and outflows";

static ENTRIES: &[CatalogEntry] = &[
    // Galaxies
    disk(
        "spiral-sa",
        "Sa spiral",
        "A large bulge dominates two tightly wrapped arms in a thin disk.",
        62000.0,
        Shape {
            arms: 2,
            winding: crate::Winding::Logarithmic,
            pitch_degrees: 9.0,
            arm_width: 0.042,
            disk_height: 0.034,
            bulge_radius: 0.34,
            warp: 0.011,
            asymmetry: 0.1,
        },
        DiskLight::Quiescent,
        false,
    ),
    disk(
        "spiral-sab",
        "Sab spiral",
        "A prominent bulge gives way to tightly wound paired ridges.",
        56000.0,
        Shape {
            arms: 2,
            winding: crate::Winding::Logarithmic,
            pitch_degrees: 13.0,
            arm_width: 0.052,
            disk_height: 0.036,
            bulge_radius: 0.276,
            warp: 0.016,
            asymmetry: 0.22,
        },
        DiskLight::Regular,
        false,
    ),
    disk(
        "spiral-sb",
        "Sb spiral",
        "Two conspicuous arms curve away from a substantial central bulge.",
        58000.0,
        Shape {
            arms: 2,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 18.0,
            arm_width: 0.061,
            disk_height: 0.041,
            bulge_radius: 0.199,
            warp: 0.025,
            asymmetry: 0.29,
        },
        DiskLight::Regular,
        false,
    ),
    disk(
        "spiral-sbc",
        "Sbc spiral",
        "A smaller bulge sits between moderately open arms with bright knots.",
        49000.0,
        Shape {
            arms: 2,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 23.0,
            arm_width: 0.066,
            disk_height: 0.037,
            bulge_radius: 0.151,
            warp: 0.032,
            asymmetry: 0.41,
        },
        DiskLight::StarForming,
        false,
    ),
    disk(
        "spiral-sc",
        "Sc spiral",
        "Three broad open arms carry more light than the small central bulge.",
        46000.0,
        Shape {
            arms: 3,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 29.0,
            arm_width: 0.082,
            disk_height: 0.035,
            bulge_radius: 0.109,
            warp: 0.043,
            asymmetry: 0.47,
        },
        DiskLight::StarForming,
        false,
    ),
    disk(
        "spiral-scd",
        "Scd spiral",
        "Four fragmented outer arms surround a weak central concentration.",
        38000.0,
        Shape {
            arms: 4,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 34.0,
            arm_width: 0.071,
            disk_height: 0.03,
            bulge_radius: 0.081,
            warp: 0.069,
            asymmetry: 0.72,
        },
        DiskLight::StarForming,
        false,
    ),
    disk(
        "spiral-sd",
        "Sd spiral",
        "Six loose, irregular ridges spread through a disk with a very small bulge.",
        30500.0,
        Shape {
            arms: 6,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 38.0,
            arm_width: 0.056,
            disk_height: 0.031,
            bulge_radius: 0.062,
            warp: 0.083,
            asymmetry: 0.82,
        },
        DiskLight::StarForming,
        false,
    ),
    disk(
        "magellanic-spiral",
        "Magellanic spiral",
        "A single dominant arm surrounds a weak core in a small asymmetric disk.",
        16000.0,
        Shape {
            arms: 1,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 37.0,
            arm_width: 0.111,
            disk_height: 0.053,
            bulge_radius: 0.057,
            warp: 0.109,
            asymmetry: 0.95,
        },
        DiskLight::StarForming,
        false,
    ),
    disk(
        "grand-design-spiral",
        "Grand design spiral",
        "Two long symmetric arms maintain continuous, well-defined ridges.",
        65000.0,
        Shape {
            arms: 2,
            winding: crate::Winding::Logarithmic,
            pitch_degrees: 22.0,
            arm_width: 0.049,
            disk_height: 0.043,
            bulge_radius: 0.189,
            warp: 0.023,
            asymmetry: 0.075,
        },
        DiskLight::Dusty,
        false,
    ),
    disk(
        "multiarmed-spiral",
        "Multiarmed spiral",
        "Five winding arms distribute star-forming regions across the disk.",
        51000.0,
        Shape {
            arms: 5,
            winding: crate::Winding::Logarithmic,
            pitch_degrees: 24.0,
            arm_width: 0.038,
            disk_height: 0.033,
            bulge_radius: 0.116,
            warp: 0.039,
            asymmetry: 0.38,
        },
        DiskLight::Regular,
        false,
    ),
    disk(
        "flocculent-spiral",
        "Flocculent spiral",
        "Short star-forming segments create a patchy disk with weak arm continuity.",
        42500.0,
        Shape {
            arms: 7,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 32.0,
            arm_width: 0.045,
            disk_height: 0.045,
            bulge_radius: 0.095,
            warp: 0.025,
            asymmetry: 0.99,
        },
        DiskLight::StarForming,
        false,
    ),
    disk(
        "lopsided-spiral",
        "Lopsided spiral",
        "One arm contributes more light and structure than its weaker companions.",
        47000.0,
        Shape {
            arms: 3,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 26.0,
            arm_width: 0.085,
            disk_height: 0.047,
            bulge_radius: 0.155,
            warp: 0.063,
            asymmetry: 0.89,
        },
        DiskLight::Dusty,
        false,
    ),
    disk(
        "warped-spiral",
        "Warped spiral",
        "The thin outer disk tilts away from its inner plane.",
        63000.0,
        Shape {
            arms: 3,
            winding: crate::Winding::Logarithmic,
            pitch_degrees: 21.0,
            arm_width: 0.068,
            disk_height: 0.028,
            bulge_radius: 0.164,
            warp: 0.174,
            asymmetry: 0.47,
        },
        DiskLight::Dusty,
        false,
    ),
    disk(
        "anemic-spiral",
        "Anemic spiral",
        "Faint smooth ridges and weak emission trace a quiet older disk.",
        53000.0,
        Shape {
            arms: 3,
            winding: crate::Winding::Logarithmic,
            pitch_degrees: 17.0,
            arm_width: 0.077,
            disk_height: 0.055,
            bulge_radius: 0.228,
            warp: 0.029,
            asymmetry: 0.21,
        },
        DiskLight::Quiescent,
        false,
    ),
    disk(
        "barred-spiral-sba",
        "SBa barred spiral",
        "An elongated bar and a large bulge anchor two close-wrapped arms.",
        68000.0,
        Shape {
            arms: 2,
            winding: crate::Winding::Logarithmic,
            pitch_degrees: 8.0,
            arm_width: 0.043,
            disk_height: 0.044,
            bulge_radius: 0.36,
            warp: 0.013,
            asymmetry: 0.17,
        },
        DiskLight::Quiescent,
        true,
    ),
    disk(
        "barred-spiral-sbab",
        "SBab barred spiral",
        "The arms start at the ends of a prominent bar and wind tightly around it.",
        64000.0,
        Shape {
            arms: 2,
            winding: crate::Winding::Logarithmic,
            pitch_degrees: 12.0,
            arm_width: 0.049,
            disk_height: 0.039,
            bulge_radius: 0.288,
            warp: 0.019,
            asymmetry: 0.24,
        },
        DiskLight::Dusty,
        true,
    ),
    disk(
        "barred-spiral-sbb",
        "SBb barred spiral",
        "Two clear ridges leave a luminous bar and open around a moderate bulge.",
        62000.0,
        Shape {
            arms: 2,
            winding: crate::Winding::Logarithmic,
            pitch_degrees: 17.0,
            arm_width: 0.058,
            disk_height: 0.04,
            bulge_radius: 0.22,
            warp: 0.03,
            asymmetry: 0.25,
        },
        DiskLight::Regular,
        true,
    ),
    disk(
        "barred-spiral-sbbc",
        "SBbc barred spiral",
        "A strong central bar anchors three moderately open arm ridges.",
        55000.0,
        Shape {
            arms: 3,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 22.0,
            arm_width: 0.062,
            disk_height: 0.036,
            bulge_radius: 0.165,
            warp: 0.029,
            asymmetry: 0.43,
        },
        DiskLight::Dusty,
        true,
    ),
    disk(
        "barred-spiral-sbc",
        "SBc barred spiral",
        "Blue star-forming ridges unwind from a bright bar and a small bulge.",
        48500.0,
        Shape {
            arms: 2,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 29.0,
            arm_width: 0.074,
            disk_height: 0.035,
            bulge_radius: 0.116,
            warp: 0.036,
            asymmetry: 0.44,
        },
        DiskLight::StarForming,
        true,
    ),
    disk(
        "barred-spiral-sbcd",
        "SBcd barred spiral",
        "A modest bar feeds multiple open arms with clumped outer ridges.",
        39000.0,
        Shape {
            arms: 4,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 33.0,
            arm_width: 0.064,
            disk_height: 0.043,
            bulge_radius: 0.092,
            warp: 0.057,
            asymmetry: 0.66,
        },
        DiskLight::StarForming,
        true,
    ),
    disk(
        "barred-spiral-sbd",
        "SBd barred spiral",
        "A thin late-type disk has a small central bar and several loose arms.",
        32200.0,
        Shape {
            arms: 5,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 37.0,
            arm_width: 0.053,
            disk_height: 0.031,
            bulge_radius: 0.069,
            warp: 0.075,
            asymmetry: 0.79,
        },
        DiskLight::StarForming,
        true,
    ),
    disk(
        "magellanic-barred-spiral",
        "Magellanic barred spiral",
        "An asymmetric compact disk has a bar and an overwhelmingly dominant arm.",
        15500.0,
        Shape {
            arms: 2,
            winding: crate::Winding::VariablePitch,
            pitch_degrees: 41.0,
            arm_width: 0.121,
            disk_height: 0.046,
            bulge_radius: 0.048,
            warp: 0.118,
            asymmetry: 0.98,
        },
        DiskLight::StarForming,
        true,
    ),
    elliptical(
        "elliptical-e0",
        "E0 elliptical",
        "Nearly round isophotes enclose a concentrated old stellar population.",
        94000.0,
        Profile::Elliptical {
            axis_ratio: 0.996,
            thickness: 0.981,
            sersic_index: 5.1,
            effective_radius: 0.294,
        },
    ),
    elliptical(
        "elliptical-e1",
        "E1 elliptical",
        "A slightly oval light profile surrounds a bright concentration of older stars.",
        74000.0,
        Profile::Elliptical {
            axis_ratio: 0.9,
            thickness: 0.81,
            sersic_index: 4.7,
            effective_radius: 0.276,
        },
    ),
    elliptical(
        "elliptical-e2",
        "E2 elliptical",
        "A mildly elongated spheroid tapers into a smooth extended halo.",
        84000.0,
        Profile::Elliptical {
            axis_ratio: 0.8,
            thickness: 0.72,
            sersic_index: 4.0,
            effective_radius: 0.326,
        },
    ),
    elliptical(
        "elliptical-e3",
        "E3 elliptical",
        "The elliptical outline is distinct while the central body remains moderately thick.",
        68500.0,
        Profile::Elliptical {
            axis_ratio: 0.7,
            thickness: 0.6,
            sersic_index: 3.8,
            effective_radius: 0.294,
        },
    ),
    elliptical(
        "elliptical-e4",
        "E4 elliptical",
        "A visibly elongated old stellar body has a marked decline away from the core.",
        59000.0,
        Profile::Elliptical {
            axis_ratio: 0.6,
            thickness: 0.53,
            sersic_index: 3.3,
            effective_radius: 0.262,
        },
    ),
    elliptical(
        "elliptical-e5",
        "E5 elliptical",
        "A flattened main body has a smooth, narrow envelope around its major axis.",
        43000.0,
        Profile::Elliptical {
            axis_ratio: 0.5,
            thickness: 0.4,
            sersic_index: 3.1,
            effective_radius: 0.238,
        },
    ),
    elliptical(
        "elliptical-e6",
        "E6 elliptical",
        "A highly elongated body tapers away from a compact nucleus.",
        32000.0,
        Profile::Elliptical {
            axis_ratio: 0.4,
            thickness: 0.32,
            sersic_index: 2.8,
            effective_radius: 0.214,
        },
    ),
    elliptical(
        "elliptical-e7",
        "E7 elliptical",
        "A strongly flattened projected profile remains smooth along the major axis.",
        29000.0,
        Profile::Elliptical {
            axis_ratio: 0.35,
            thickness: 0.27,
            sersic_index: 2.5,
            effective_radius: 0.184,
        },
    ),
    // Star clusters
    cluster(
        "globular-class-i",
        "Globular concentration class I",
        "Very high central concentration produces a luminous compact core.",
        104.0,
        Profile::GlobularCluster {
            stars: 1680,
            core_radius: 0.077,
            outer_radius: 0.89,
            giant_fraction: 0.075,
            temperature_scale: 0.94,
        },
    ),
    cluster(
        "globular-class-ii",
        "Globular concentration class II",
        "A dense core gives way to a well-populated outer halo.",
        112.0,
        Profile::GlobularCluster {
            stars: 1540,
            core_radius: 0.094,
            outer_radius: 0.92,
            giant_fraction: 0.09,
            temperature_scale: 0.96,
        },
    ),
    cluster(
        "globular-class-iii",
        "Globular concentration class III",
        "The distinct nucleus sits inside a pronounced falloff in star density.",
        90.0,
        Profile::GlobularCluster {
            stars: 1390,
            core_radius: 0.121,
            outer_radius: 0.91,
            giant_fraction: 0.107,
            temperature_scale: 1.0,
        },
    ),
    cluster(
        "globular-class-iv",
        "Globular concentration class IV",
        "A bright core broadens into moderately concentrated layers.",
        84.0,
        Profile::GlobularCluster {
            stars: 1250,
            core_radius: 0.148,
            outer_radius: 0.9,
            giant_fraction: 0.115,
            temperature_scale: 1.04,
        },
    ),
    cluster(
        "globular-class-v",
        "Globular concentration class V",
        "A moderately compact center shares light with a broad stellar envelope.",
        86.0,
        Profile::GlobularCluster {
            stars: 1100,
            core_radius: 0.186,
            outer_radius: 0.93,
            giant_fraction: 0.12,
            temperature_scale: 1.03,
        },
    ),
    cluster(
        "globular-class-vi",
        "Globular concentration class VI",
        "A central enhancement is apparent across a wide distribution of stars.",
        79.0,
        Profile::GlobularCluster {
            stars: 940,
            core_radius: 0.219,
            outer_radius: 0.92,
            giant_fraction: 0.112,
            temperature_scale: 1.01,
        },
    ),
    cluster(
        "globular-class-vii",
        "Globular concentration class VII",
        "A loose intermediate core blends into the surrounding population.",
        74.0,
        Profile::GlobularCluster {
            stars: 805,
            core_radius: 0.249,
            outer_radius: 0.91,
            giant_fraction: 0.099,
            temperature_scale: 1.01,
        },
    ),
    cluster(
        "globular-class-viii",
        "Globular concentration class VIII",
        "The dispersed inner population is still richer than the surrounding stars.",
        72.0,
        Profile::GlobularCluster {
            stars: 690,
            core_radius: 0.278,
            outer_radius: 0.9,
            giant_fraction: 0.111,
            temperature_scale: 0.97,
        },
    ),
    cluster(
        "globular-class-ix",
        "Globular concentration class IX",
        "A broad center and modest density gradient give individual stars more separation.",
        61.0,
        Profile::GlobularCluster {
            stars: 555,
            core_radius: 0.309,
            outer_radius: 0.89,
            giant_fraction: 0.098,
            temperature_scale: 0.95,
        },
    ),
    cluster(
        "globular-class-x",
        "Globular concentration class X",
        "The faint central concentration covers much of the inner cluster.",
        55.0,
        Profile::GlobularCluster {
            stars: 429,
            core_radius: 0.342,
            outer_radius: 0.88,
            giant_fraction: 0.105,
            temperature_scale: 0.94,
        },
    ),
    cluster(
        "globular-class-xi",
        "Globular concentration class XI",
        "Sparse stars form a wide core with little central enhancement.",
        51.0,
        Profile::GlobularCluster {
            stars: 331,
            core_radius: 0.377,
            outer_radius: 0.87,
            giant_fraction: 0.093,
            temperature_scale: 0.91,
        },
    ),
    cluster(
        "globular-class-xii",
        "Globular concentration class XII",
        "A near-diffuse core merges into a low-density outer population.",
        63.0,
        Profile::GlobularCluster {
            stars: 235,
            core_radius: 0.417,
            outer_radius: 0.91,
            giant_fraction: 0.091,
            temperature_scale: 0.93,
        },
    ),
    // Stars
    star(
        MAIN_SEQUENCE,
        "star-o5-v",
        "O5 V star",
        "A very hot massive hydrogen-burning star with a broad blue photosphere.",
        14.5,
        Profile::Star {
            temperature_kelvin: 41000.0,
            limb_darkening: 0.32,
            granulation: 0.13,
            activity: 0.025,
        },
    ),
    star(
        MAIN_SEQUENCE,
        "star-o9-v",
        "O9 V star",
        "A later O dwarf retains a hot, almost featureless photosphere at a smaller radius.",
        7.7,
        Profile::Star {
            temperature_kelvin: 33700.0,
            limb_darkening: 0.35,
            granulation: 0.15,
            activity: 0.03,
        },
    ),
    star(
        MAIN_SEQUENCE,
        "star-b1-v",
        "B1 V star",
        "A hot early-B dwarf has a luminous blue-white disk and subtle surface texture.",
        5.2,
        Profile::Star {
            temperature_kelvin: 25400.0,
            limb_darkening: 0.39,
            granulation: 0.17,
            activity: 0.047,
        },
    ),
    star(
        MAIN_SEQUENCE,
        "star-b5-v",
        "B5 V star",
        "A less massive blue-white dwarf shows slightly stronger limb darkening.",
        3.1,
        Profile::Star {
            temperature_kelvin: 15400.0,
            limb_darkening: 0.44,
            granulation: 0.22,
            activity: 0.059,
        },
    ),
    star(
        MAIN_SEQUENCE,
        "star-a0-v",
        "A0 V star",
        "A white main-sequence photosphere has fine, low-contrast surface structure.",
        2.2,
        Profile::Star {
            temperature_kelvin: 9750.0,
            limb_darkening: 0.49,
            granulation: 0.24,
            activity: 0.064,
        },
    ),
    star(
        MAIN_SEQUENCE,
        "star-a5-v",
        "A5 V star",
        "A cooler white main-sequence photosphere has a more pronounced center-to-limb gradient.",
        1.67,
        Profile::Star {
            temperature_kelvin: 8100.0,
            limb_darkening: 0.54,
            granulation: 0.32,
            activity: 0.071,
        },
    ),
    star(
        MAIN_SEQUENCE,
        "star-f0-v",
        "F0 V star",
        "A yellow-white photosphere shows stronger convection texture than hotter A dwarfs.",
        1.45,
        Profile::Star {
            temperature_kelvin: 7300.0,
            limb_darkening: 0.57,
            granulation: 0.45,
            activity: 0.12,
        },
    ),
    star(
        MAIN_SEQUENCE,
        "star-g2-v",
        "G2 V star",
        "A Sun-like photosphere shows granulation, localized activity, and a darkened limb.",
        1.0,
        Profile::Star {
            temperature_kelvin: 5772.0,
            limb_darkening: 0.62,
            granulation: 0.8,
            activity: 0.43,
        },
    ),
    star(
        MAIN_SEQUENCE,
        "star-k0-v",
        "K0 V star",
        "A small orange dwarf has stronger limb darkening and active regions.",
        0.85,
        Profile::Star {
            temperature_kelvin: 5250.0,
            limb_darkening: 0.67,
            granulation: 0.67,
            activity: 0.48,
        },
    ),
    star(
        MAIN_SEQUENCE,
        "star-m1-v",
        "M1 V star",
        "An early red dwarf has a small cool photosphere and active regions.",
        0.48,
        Profile::Star {
            temperature_kelvin: 3660.0,
            limb_darkening: 0.72,
            granulation: 0.56,
            activity: 0.63,
        },
    ),
    star(
        MAIN_SEQUENCE,
        "star-m6-v",
        "M6 V star",
        "A very small late M dwarf is cool and displays comparatively strong magnetic activity.",
        0.135,
        Profile::Star {
            temperature_kelvin: 2850.0,
            limb_darkening: 0.79,
            granulation: 0.43,
            activity: 0.85,
        },
    ),
    star(
        GIANTS,
        "star-f5-iv",
        "F5 subgiant",
        "A yellow-white star expands beyond the main sequence and develops stronger convection.",
        2.1,
        Profile::Star {
            temperature_kelvin: 6500.0,
            limb_darkening: 0.56,
            granulation: 0.52,
            activity: 0.18,
        },
    ),
    star(
        GIANTS,
        "star-g5-iv",
        "G5 subgiant",
        "A cooler subgiant has a larger convective photosphere than a solar-type dwarf.",
        2.85,
        Profile::Star {
            temperature_kelvin: 5520.0,
            limb_darkening: 0.64,
            granulation: 0.71,
            activity: 0.24,
        },
    ),
    star(
        GIANTS,
        "star-k0-iii",
        "K0 giant",
        "An orange giant shows a broadened convective atmosphere and softly darkened limb.",
        11.4,
        Profile::Star {
            temperature_kelvin: 4820.0,
            limb_darkening: 0.7,
            granulation: 0.7,
            activity: 0.17,
        },
    ),
    star(
        GIANTS,
        "star-k5-iii",
        "K5 giant",
        "An extended cooler orange giant has rougher surface contrast than a K0 giant.",
        30.0,
        Profile::Star {
            temperature_kelvin: 3980.0,
            limb_darkening: 0.73,
            granulation: 0.77,
            activity: 0.24,
        },
    ),
    star(
        GIANTS,
        "star-m3-iii",
        "M3 giant",
        "A large red giant has a diffuse limb and conspicuously mottled convection.",
        76.0,
        Profile::Star {
            temperature_kelvin: 3500.0,
            limb_darkening: 0.79,
            granulation: 0.84,
            activity: 0.3,
        },
    ),
    star(
        GIANTS,
        "red-clump-giant",
        "Red clump giant",
        "A representative core-helium-burning giant has a relatively compact orange photosphere.",
        9.2,
        Profile::Star {
            temperature_kelvin: 4680.0,
            limb_darkening: 0.69,
            granulation: 0.66,
            activity: 0.095,
        },
    ),
    star(
        GIANTS,
        "mira-variable-photosphere",
        "Mira variable photosphere",
        "A snapshot near a cool phase of a pulsating, extended asymptotic giant.",
        320.0,
        Profile::Star {
            temperature_kelvin: 2680.0,
            limb_darkening: 0.87,
            granulation: 0.94,
            activity: 0.52,
        },
    ),
    star(
        SUPERGIANTS,
        "star-b0-ia",
        "B0 blue supergiant",
        "A hot luminous blue star has a much larger photosphere than a blue main-sequence dwarf.",
        25.0,
        Profile::Star {
            temperature_kelvin: 27100.0,
            limb_darkening: 0.42,
            granulation: 0.18,
            activity: 0.033,
        },
    ),
    star(
        SUPERGIANTS,
        "star-a2-ia",
        "A2 white supergiant",
        "A bright near-white supergiant has a broad photosphere with faint mottling.",
        118.0,
        Profile::Star {
            temperature_kelvin: 8950.0,
            limb_darkening: 0.52,
            granulation: 0.31,
            activity: 0.16,
        },
    ),
    star(
        SUPERGIANTS,
        "star-f8-ia",
        "F8 yellow supergiant",
        "An extended yellow photosphere shows a pronounced limb and broad convection.",
        230.0,
        Profile::Star {
            temperature_kelvin: 6070.0,
            limb_darkening: 0.61,
            granulation: 0.66,
            activity: 0.21,
        },
    ),
    star(
        SUPERGIANTS,
        "star-k2-iab",
        "K2 orange supergiant",
        "A low-gravity orange photosphere is much larger and coarser than a K giant.",
        390.0,
        Profile::Star {
            temperature_kelvin: 4100.0,
            limb_darkening: 0.76,
            granulation: 0.83,
            activity: 0.37,
        },
    ),
    star(
        SUPERGIANTS,
        "star-m2-iab",
        "M2 red supergiant",
        "A very extended cool photosphere shows large, conspicuous convective cells.",
        760.0,
        Profile::Star {
            temperature_kelvin: 3650.0,
            limb_darkening: 0.82,
            granulation: 0.98,
            activity: 0.46,
        },
    ),
    star(
        DEGENERATE,
        "white-dwarf-hot-da",
        "Hot DA white dwarf",
        "A compact hydrogen-atmosphere remnant has a hot, nearly smooth photosphere.",
        0.0115,
        Profile::Star {
            temperature_kelvin: 39800.0,
            limb_darkening: 0.31,
            granulation: 0.016,
            activity: 0.0,
        },
    ),
    star(
        DEGENERATE,
        "white-dwarf-da",
        "DA white dwarf",
        "A hydrogen-atmosphere remnant at moderate temperature has a clean white photosphere.",
        0.0124,
        Profile::Star {
            temperature_kelvin: 17400.0,
            limb_darkening: 0.46,
            granulation: 0.028,
            activity: 0.0,
        },
    ),
    star(
        DEGENERATE,
        "white-dwarf-cool-da",
        "Cool DA white dwarf",
        "A small cooling remnant has a warmer white color and a more pronounced limb.",
        0.0089,
        Profile::Star {
            temperature_kelvin: 8250.0,
            limb_darkening: 0.59,
            granulation: 0.071,
            activity: 0.0,
        },
    ),
    star(
        DEGENERATE,
        "white-dwarf-cool-dc",
        "Cool DC white dwarf",
        "A cool featureless-spectrum remnant with an Earth-sized, smooth photosphere.",
        0.0102,
        Profile::Star {
            temperature_kelvin: 5050.0,
            limb_darkening: 0.65,
            granulation: 0.033,
            activity: 0.0,
        },
    ),
    // Nebulae and clouds
    cloud(
        EMISSION,
        "orion-nebula",
        "Orion Nebula",
        "A broad ionized front and thick outer gas frame a cavity sculpted by massive young stars.",
        11.5,
        Profile::Cloud {
            shape: CloudShape::Diffuse,
            axis_ratio: 0.71,
            cavity: 0.32,
            thickness: 0.217,
            structure: 0.74,
        },
        CloudLight::IonizedMix,
    ),
    cloud(
        EMISSION,
        "lagoon-nebula",
        "Lagoon Nebula",
        "Folded luminous gas surrounds a prominent dust lane and dense clumps.",
        46.0,
        Profile::Cloud {
            shape: CloudShape::Filaments,
            axis_ratio: 0.67,
            cavity: 0.24,
            thickness: 0.135,
            structure: 0.82,
        },
        CloudLight::Hydrogen,
    ),
    cloud(
        EMISSION,
        "eagle-pillars",
        "Eagle Nebula pillars",
        "Surviving dense columns rise from a photo-eroded star-forming cloud.",
        3.1,
        Profile::Cloud {
            shape: CloudShape::Pillars,
            axis_ratio: 0.42,
            cavity: 0.23,
            thickness: 0.118,
            structure: 0.63,
        },
        CloudLight::Hydrogen,
    ),
    cloud(
        EMISSION,
        "carina-nebula",
        "Carina Nebula",
        "Clumpy pillars and diffuse ionization fronts edge a large wind-carved cavity.",
        115.0,
        Profile::Cloud {
            shape: CloudShape::Pillars,
            axis_ratio: 0.6,
            cavity: 0.55,
            thickness: 0.21,
            structure: 0.87,
        },
        CloudLight::IonizedMix,
    ),
    cloud(
        EMISSION,
        "rosette-nebula",
        "Rosette Nebula",
        "A ring of ionized gas surrounds a wide region cleared by young stellar winds.",
        64.0,
        Profile::Cloud {
            shape: CloudShape::Shell,
            axis_ratio: 0.89,
            cavity: 0.63,
            thickness: 0.156,
            structure: 0.52,
        },
        CloudLight::Hydrogen,
    ),
    cloud(
        EMISSION,
        "heart-nebula",
        "Heart Nebula",
        "Bright knotty gas rims a broad cavity excavated by a young central cluster.",
        99.0,
        Profile::Cloud {
            shape: CloudShape::Shell,
            axis_ratio: 0.76,
            cavity: 0.5,
            thickness: 0.241,
            structure: 0.75,
        },
        CloudLight::Hydrogen,
    ),
    cloud(
        EMISSION,
        "north-america-nebula",
        "North America Nebula",
        "Irregular broad emission is bounded by an obscuring dust front.",
        57.0,
        Profile::Cloud {
            shape: CloudShape::Diffuse,
            axis_ratio: 0.56,
            cavity: 0.18,
            thickness: 0.193,
            structure: 0.92,
        },
        CloudLight::Hydrogen,
    ),
    cloud(
        EMISSION,
        "tarantula-nebula",
        "Tarantula Nebula",
        "Interwoven ionized filaments fan out around an intense compact nursery.",
        285.0,
        Profile::Cloud {
            shape: CloudShape::Filaments,
            axis_ratio: 0.81,
            cavity: 0.35,
            thickness: 0.245,
            structure: 0.96,
        },
        CloudLight::IonizedMix,
    ),
    cloud(
        EMISSION,
        "n44-superbubble",
        "N44 superbubble",
        "A large hollow cavity is bounded by uneven compressed ionized gas.",
        110.0,
        Profile::Cloud {
            shape: CloudShape::Shell,
            axis_ratio: 0.82,
            cavity: 0.74,
            thickness: 0.092,
            structure: 0.66,
        },
        CloudLight::IonizedMix,
    ),
    cloud(
        REFLECTION,
        "pleiades-reflection-nebula",
        "Pleiades reflection nebula",
        "Blue starlight picks out layered ridges in a passing sheet of dust.",
        7.8,
        Profile::Cloud {
            shape: CloudShape::Filaments,
            axis_ratio: 0.49,
            cavity: 0.18,
            thickness: 0.071,
            structure: 0.79,
        },
        CloudLight::Reflection,
    ),
    cloud(
        REFLECTION,
        "iris-nebula",
        "Iris Nebula",
        "Bright illuminated scattering surfaces surround a cavity within a dense dusty cloud.",
        3.1,
        Profile::Cloud {
            shape: CloudShape::Barrel,
            axis_ratio: 0.73,
            cavity: 0.41,
            thickness: 0.178,
            structure: 0.72,
        },
        CloudLight::Reflection,
    ),
    cloud(
        REFLECTION,
        "m78-reflection-nebula",
        "M78 reflection nebula",
        "A broad reflected glow picks out clumpy dust threaded by obscuring ribbons.",
        4.1,
        Profile::Cloud {
            shape: CloudShape::Diffuse,
            axis_ratio: 0.64,
            cavity: 0.15,
            thickness: 0.23,
            structure: 0.66,
        },
        CloudLight::Reflection,
    ),
    cloud(
        REFLECTION,
        "ngc-1999-reflection-nebula",
        "NGC 1999 reflection nebula",
        "Nearby starlight illuminates a dust sheet with an open, irregular cavity.",
        0.92,
        Profile::Cloud {
            shape: CloudShape::Diffuse,
            axis_ratio: 0.72,
            cavity: 0.86,
            thickness: 0.125,
            structure: 0.61,
        },
        CloudLight::Reflection,
    ),
    cloud(
        REFLECTION,
        "witch-head-nebula",
        "Witch Head Nebula",
        "An elongated, faint scattering sheet has a thin curved illuminated edge.",
        25.0,
        Profile::Cloud {
            shape: CloudShape::BowShock,
            axis_ratio: 0.38,
            cavity: 0.26,
            thickness: 0.092,
            structure: 0.89,
        },
        CloudLight::Reflection,
    ),
    cloud(
        DARK,
        "barnard-68-globule",
        "Barnard 68 globule",
        "A compact, nearly round opaque core absorbs the light of background stars.",
        0.24,
        Profile::Cloud {
            shape: CloudShape::FilledCenter,
            axis_ratio: 0.87,
            cavity: 0.11,
            thickness: 0.25,
            structure: 0.25,
        },
        CloudLight::Dust,
    ),
    cloud(
        DARK,
        "horsehead-nebula",
        "Horsehead Nebula",
        "A tall dense pillar protrudes from a cloud and catches light along its edge.",
        1.8,
        Profile::Cloud {
            shape: CloudShape::Pillars,
            axis_ratio: 0.35,
            cavity: 0.17,
            thickness: 0.179,
            structure: 0.78,
        },
        CloudLight::Dust,
    ),
    cloud(
        DARK,
        "coalsack-nebula",
        "Coalsack Nebula",
        "A broad dense bank of molecular dust obscures a large patch of the Milky Way.",
        26.0,
        Profile::Cloud {
            shape: CloudShape::Diffuse,
            axis_ratio: 0.72,
            cavity: 0.09,
            thickness: 0.305,
            structure: 0.44,
        },
        CloudLight::Dust,
    ),
    cloud(
        DARK,
        "pipe-nebula",
        "Pipe Nebula",
        "Connected dark lanes and globules run through a large elongated dust cloud.",
        21.0,
        Profile::Cloud {
            shape: CloudShape::Filaments,
            axis_ratio: 0.31,
            cavity: 0.27,
            thickness: 0.15,
            structure: 0.68,
        },
        CloudLight::Dust,
    ),
    cloud(
        DARK,
        "musca-filament",
        "Musca molecular filament",
        "A narrow molecular spine sits among much fainter striations.",
        11.0,
        Profile::Cloud {
            shape: CloudShape::Filaments,
            axis_ratio: 0.18,
            cavity: 0.13,
            thickness: 0.045,
            structure: 0.36,
        },
        CloudLight::Dust,
    ),
    cloud(
        PLANETARY,
        "helix-nebula",
        "Helix Nebula",
        "A thick ring surrounds an open center and contains radial cometary knots.",
        1.45,
        Profile::Cloud {
            shape: CloudShape::Torus,
            axis_ratio: 0.84,
            cavity: 0.58,
            thickness: 0.178,
            structure: 0.86,
        },
        CloudLight::Oxygen,
    ),
    cloud(
        PLANETARY,
        "ring-nebula",
        "Ring Nebula",
        "A tilted barrel with an open center projects a prominent luminous ring.",
        0.82,
        Profile::Cloud {
            shape: CloudShape::Barrel,
            axis_ratio: 0.64,
            cavity: 0.62,
            thickness: 0.086,
            structure: 0.36,
        },
        CloudLight::Oxygen,
    ),
    cloud(
        PLANETARY,
        "dumbbell-nebula",
        "Dumbbell Nebula",
        "Two relatively broad ionized lobes flare on either side of a wide waist.",
        1.25,
        Profile::Cloud {
            shape: CloudShape::Bipolar,
            axis_ratio: 0.8,
            cavity: 0.46,
            thickness: 0.217,
            structure: 0.61,
        },
        CloudLight::IonizedMix,
    ),
    cloud(
        PLANETARY,
        "hourglass-nebula-mycn18",
        "Hourglass Nebula",
        "Fine narrow walls trace opposite lobes emerging from a compact waist.",
        0.3,
        Profile::Cloud {
            shape: CloudShape::Bipolar,
            axis_ratio: 0.36,
            cavity: 0.71,
            thickness: 0.043,
            structure: 0.4,
        },
        CloudLight::Hydrogen,
    ),
    cloud(
        PLANETARY,
        "butterfly-nebula-ngc6302",
        "Butterfly Nebula",
        "An opaque central belt constrains two elongated, irregular wings of expelled gas.",
        1.65,
        Profile::Cloud {
            shape: CloudShape::Bipolar,
            axis_ratio: 0.53,
            cavity: 0.61,
            thickness: 0.112,
            structure: 0.96,
        },
        CloudLight::StellarWind,
    ),
    cloud(
        PLANETARY,
        "cats-eye-nebula",
        "Cat’s Eye Nebula",
        "Successive expanding gas shells surround a complex compact core.",
        0.71,
        Profile::Cloud {
            shape: CloudShape::NestedShell,
            axis_ratio: 0.86,
            cavity: 0.47,
            thickness: 0.059,
            structure: 0.37,
        },
        CloudLight::Oxygen,
    ),
    cloud(
        PLANETARY,
        "necklace-nebula",
        "Necklace Nebula",
        "Dense bright knots are strung along a thin equatorial ring.",
        0.61,
        Profile::Cloud {
            shape: CloudShape::Torus,
            axis_ratio: 0.47,
            cavity: 0.74,
            thickness: 0.041,
            structure: 0.98,
        },
        CloudLight::IonizedMix,
    ),
    cloud(
        PLANETARY,
        "saturn-nebula",
        "Saturn Nebula",
        "Opposed narrow wing-like extensions project along the major axis.",
        0.47,
        Profile::Cloud {
            shape: CloudShape::Jets,
            axis_ratio: 0.26,
            cavity: 0.34,
            thickness: 0.079,
            structure: 0.62,
        },
        CloudLight::Oxygen,
    ),
    cloud(
        PLANETARY,
        "blue-snowball-nebula",
        "Blue Snowball Nebula",
        "A compact ionized shell has a smooth ellipsoidal boundary and bright rim.",
        0.3,
        Profile::Cloud {
            shape: CloudShape::Shell,
            axis_ratio: 0.92,
            cavity: 0.51,
            thickness: 0.099,
            structure: 0.23,
        },
        CloudLight::Oxygen,
    ),
    cloud(
        PLANETARY,
        "jewel-bug-nebula",
        "Jewel Bug Nebula",
        "A dense, small dusty envelope has sharply compressed walls around the young nebula.",
        0.15,
        Profile::Cloud {
            shape: CloudShape::Barrel,
            axis_ratio: 0.57,
            cavity: 0.27,
            thickness: 0.129,
            structure: 0.73,
        },
        CloudLight::StellarWind,
    ),
    cloud(
        PLANETARY,
        "ngc5189-planetary-nebula",
        "NGC 5189 planetary nebula",
        "Multiple opposed lobes and tangled knots outline a complex evolved nebula.",
        1.08,
        Profile::Cloud {
            shape: CloudShape::Quadrupolar,
            axis_ratio: 0.63,
            cavity: 0.4,
            thickness: 0.093,
            structure: 0.88,
        },
        CloudLight::IonizedMix,
    ),
    cloud(
        REMNANTS,
        "crab-nebula-remnant",
        "Crab Nebula",
        "Bright central pulsar-wind emission extends through a filament-rich envelope.",
        5.5,
        Profile::Cloud {
            shape: CloudShape::FilledCenter,
            axis_ratio: 0.63,
            cavity: 0.2,
            thickness: 0.205,
            structure: 0.94,
        },
        CloudLight::Synchrotron,
    ),
    cloud(
        REMNANTS,
        "cygnus-loop-remnant",
        "Cygnus Loop",
        "Very thin filamentary shocks break up the rim of a large expanding remnant.",
        57.0,
        Profile::Cloud {
            shape: CloudShape::Filaments,
            axis_ratio: 0.82,
            cavity: 0.65,
            thickness: 0.056,
            structure: 0.95,
        },
        CloudLight::Shock,
    ),
    cloud(
        REMNANTS,
        "cassiopeia-a-remnant",
        "Cassiopeia A",
        "A young, near-round remnant contains uneven shock fronts and clumped ejecta.",
        8.3,
        Profile::Cloud {
            shape: CloudShape::Shell,
            axis_ratio: 0.84,
            cavity: 0.54,
            thickness: 0.127,
            structure: 0.91,
        },
        CloudLight::Shock,
    ),
    cloud(
        REMNANTS,
        "tycho-remnant",
        "Tycho’s supernova remnant",
        "A thin exterior blast wave surrounds a second, more structured shell of ejecta.",
        8.5,
        Profile::Cloud {
            shape: CloudShape::NestedShell,
            axis_ratio: 0.94,
            cavity: 0.69,
            thickness: 0.048,
            structure: 0.54,
        },
        CloudLight::Shock,
    ),
    cloud(
        REMNANTS,
        "kepler-remnant",
        "Kepler’s supernova remnant",
        "An asymmetric shock brightens along the side facing denser ambient gas.",
        6.4,
        Profile::Cloud {
            shape: CloudShape::BowShock,
            axis_ratio: 0.74,
            cavity: 0.48,
            thickness: 0.092,
            structure: 0.77,
        },
        CloudLight::Shock,
    ),
    cloud(
        REMNANTS,
        "n132d-remnant",
        "N132D supernova remnant",
        "An oval remnant has a broken, radiative rim containing irregular ejecta filaments.",
        39.0,
        Profile::Cloud {
            shape: CloudShape::Filaments,
            axis_ratio: 0.68,
            cavity: 0.56,
            thickness: 0.117,
            structure: 0.88,
        },
        CloudLight::Shock,
    ),
    cloud(
        REMNANTS,
        "w49b-remnant",
        "W49B supernova remnant",
        "Elongated barrel-like inner ejecta have more structure than the outer edge.",
        19.0,
        Profile::Cloud {
            shape: CloudShape::Barrel,
            axis_ratio: 0.47,
            cavity: 0.39,
            thickness: 0.21,
            structure: 0.76,
        },
        CloudLight::Shock,
    ),
    cloud(
        OUTFLOWS,
        "red-rectangle-nebula",
        "Red Rectangle Nebula",
        "Light from a dusty binary escapes along two opposing cavities with steep walls.",
        0.14,
        Profile::Cloud {
            shape: CloudShape::Bipolar,
            axis_ratio: 0.44,
            cavity: 0.68,
            thickness: 0.069,
            structure: 0.57,
        },
        CloudLight::StellarWind,
    ),
    cloud(
        OUTFLOWS,
        "herbig-haro-34",
        "Herbig–Haro 34",
        "Narrow collimated stellar jets break into separated knots and shocks.",
        1.45,
        Profile::Cloud {
            shape: CloudShape::Jets,
            axis_ratio: 0.16,
            cavity: 0.19,
            thickness: 0.038,
            structure: 0.93,
        },
        CloudLight::Shock,
    ),
    cloud(
        OUTFLOWS,
        "mira-bow-shock",
        "Mira bow shock",
        "A thin bow marks the interaction of a stellar wind with the surrounding medium.",
        1.75,
        Profile::Cloud {
            shape: CloudShape::BowShock,
            axis_ratio: 0.65,
            cavity: 0.56,
            thickness: 0.058,
            structure: 0.61,
        },
        CloudLight::StellarWind,
    ),
    cloud(
        OUTFLOWS,
        "homunculus-nebula",
        "Homunculus Nebula",
        "Two substantial dusty lobes enclose the ejecta of a massive stellar eruption.",
        0.49,
        Profile::Cloud {
            shape: CloudShape::Bipolar,
            axis_ratio: 0.7,
            cavity: 0.57,
            thickness: 0.153,
            structure: 0.34,
        },
        CloudLight::StellarWind,
    ),
    cloud(
        OUTFLOWS,
        "southern-crab-nebula",
        "Southern Crab Nebula",
        "Nested-looking pairs of outflow lobes extend from a symbiotic star system.",
        1.2,
        Profile::Cloud {
            shape: CloudShape::Quadrupolar,
            axis_ratio: 0.46,
            cavity: 0.63,
            thickness: 0.074,
            structure: 0.75,
        },
        CloudLight::StellarWind,
    ),
    cloud(
        OUTFLOWS,
        "crescent-nebula-ngc6888",
        "Crescent Nebula",
        "Fast Wolf–Rayet winds compress a ragged oval shell of earlier stellar ejecta.",
        12.5,
        Profile::Cloud {
            shape: CloudShape::Shell,
            axis_ratio: 0.59,
            cavity: 0.66,
            thickness: 0.094,
            structure: 0.92,
        },
        CloudLight::StellarWind,
    ),
];

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::DeepField;

    #[test]
    fn every_catalog_entry_is_valid_and_has_a_stable_unique_id() {
        let mut ids = BTreeSet::new();
        let mut seeds = BTreeSet::new();
        let mut categories = BTreeMap::new();
        let mut recipes = Vec::new();
        for entry in entries() {
            assert!(ids.insert(entry.id), "duplicate ID {}", entry.id);
            assert!(
                seeds.insert(entry.default_seed()),
                "duplicate seed {}",
                entry.id
            );
            assert!(std::ptr::eq(get(entry.id).unwrap(), entry));
            assert!(!entry.description.is_empty());
            assert!(!entry.name.is_empty());
            assert!(!entry.subcategory.is_empty());
            *categories.entry(entry.category).or_insert(0) += 1;
            let recipe = entry.recipe(entry.default_seed());
            recipe
                .validate()
                .unwrap_or_else(|error| panic!("{}: {error}", entry.id));
            assert_eq!(recipe.family, entry.family());
            assert_eq!(recipe, entry.recipe(entry.default_seed()));
            let mut reseeded = entry.recipe(23);
            assert_eq!(reseeded.seed, 23);
            reseeded.seed = recipe.seed;
            assert_eq!(reseeded, recipe);
            recipes.push(recipe);
        }
        assert!(entries().len() >= 100);
        assert_eq!(categories.len(), 4);
        assert!(get("unknown-catalog-entry").is_none());
        let library = DeepField::new("Formation catalog", recipes).unwrap();
        assert_eq!(
            library,
            DeepField::from_bytes(&library.to_bytes().unwrap()).unwrap()
        );
    }

    #[test]
    fn studies_differ_in_structure_beyond_size_color_or_seed() {
        let mut profiles = BTreeMap::new();
        for entry in entries() {
            let recipe = entry.recipe(0);
            let profile = recipe.profile.map(|profile| {
                let mut value = serde_json::to_value(profile).unwrap();
                if let Some(fields) = value.as_object_mut() {
                    fields.remove("temperature_kelvin");
                }
                value
            });
            let key = serde_json::to_string(&(recipe.family, recipe.shape, profile)).unwrap();
            if let Some(duplicate) = profiles.insert(key, entry.id) {
                panic!("{duplicate} and {} have the same structure", entry.id);
            }
        }
        assert!(profiles.len() >= 100);
    }

    #[test]
    fn first_flight_has_forty_types_across_every_family_and_cloud_shape() {
        let mut ids = BTreeSet::new();
        let mut families = Vec::new();
        let mut cloud_shapes = Vec::new();
        for &id in FIRST_FLIGHT_TYPES {
            assert!(ids.insert(id), "duplicate first flight ID {id}");
            let entry = get(id).unwrap_or_else(|| panic!("unknown first flight ID {id}"));
            families.push(entry.family());
            if let Some(Profile::Cloud { shape, .. }) = entry.recipe(0).profile {
                cloud_shapes.push(shape);
            }
        }
        assert_eq!(ids.len(), 40);
        for family in crate::SUPPORTED_FAMILIES {
            assert!(families.contains(family), "missing {family:?}");
        }
        for shape in CloudShape::ALL {
            assert!(cloud_shapes.contains(shape), "missing {shape:?}");
        }
    }
}
