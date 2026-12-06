use std::f32::consts::TAU;

use super::{
    Family, GENERATOR_REVISION, Profile, Recipe, SOLAR_RADIUS_LIGHT_YEARS, Sample, Winding, compile,
};

#[test]
fn formation_names_read_in_sentence_case_and_keep_exact_file_identifiers() {
    let recipe = Recipe::star("solar--photosphere-7", 71);
    assert_eq!(recipe.display_name(), "Solar photosphere 7");
    let library = super::DeepField::new("Stellar studies", vec![recipe.clone()]).unwrap();
    let imported = super::DeepField::from_bytes(&library.to_bytes().unwrap()).unwrap();
    assert_eq!(imported.formations[0], recipe);
    assert_eq!(imported.formations[0].id, "solar--photosphere-7");
}

#[test]
fn identity_renaming_and_sample_order_do_not_change_a_fixed_seed() {
    let recipe = Recipe::spiral("morphology-study", 0xfedc_ba98_7654_3210);
    let original = compile(&recipe).unwrap();
    let mut renamed_recipe = recipe.clone();
    renamed_recipe.id = String::from("morphology-study-revised");
    let renamed = compile(&renamed_recipe).unwrap();
    let samples: Vec<_> = (0..32)
        .map(|index| {
            let point = original.arm_point(index % 2, index as f32 / 32.0).unwrap();
            (point, original.sample(point))
        })
        .collect();
    for (point, sample) in samples.into_iter().rev() {
        assert_eq!(renamed.sample(point), sample);
    }

    renamed_recipe.seed ^= 1 << 60;
    let variant = compile(&renamed_recipe).unwrap();
    assert_ne!(variant.arm_point(1, 0.53), original.arm_point(1, 0.53));
    assert_ne!(
        variant.sample([0.38, 0.55, 0.01]),
        original.sample([0.38, 0.55, 0.01])
    );
}

#[test]
fn appearance_parameters_and_winding_are_independently_editable() {
    let recipe = Recipe::spiral("editable", 1541);
    let original = compile(&recipe).unwrap();
    let mut altered = recipe.clone();
    altered.appearance.gas_color = [0.2, 0.8, 0.51];
    let tinted = compile(&altered).unwrap();
    let mut changed_gas = false;
    for step in 1..16 {
        let progress = step as f32 / 16.0;
        assert_eq!(
            tinted.arm_point(0, progress),
            original.arm_point(0, progress)
        );
        let location = original.arm_point(0, progress).unwrap();
        let painted = tinted.sample(location);
        let initial = original.sample(location);
        assert_eq!(painted.stars, initial.stars);
        assert_eq!(painted.dust, initial.dust);
        changed_gas |= painted.gas != initial.gas;
    }
    assert!(changed_gas);

    altered.shape.winding = Winding::Logarithmic;
    let logarithmic = compile(&altered).unwrap();
    assert_ne!(logarithmic.arm_point(0, 0.85), original.arm_point(0, 0.85));
    altered.shape.arms = 5;
    let more_arms = compile(&altered).unwrap();
    assert_eq!(more_arms.arm_count(), 5);
    assert!(more_arms.arm_point(4, 0.5).is_some());
    assert!(more_arms.arm_point(5, 0.5).is_none());
    assert!(more_arms.arm_point(0, f32::NAN).is_none());
}

#[test]
fn both_families_keep_thin_gas_and_dust_in_the_arm_region() {
    for seed in 0..16 {
        for recipe in [
            Recipe::spiral("spiral", seed),
            Recipe::barred_spiral("barred", seed),
        ] {
            let model = compile(&recipe).unwrap();
            let samples: Vec<_> = (0..128)
                .map(|index| {
                    let angle = index as f32 / 128.0 * TAU;
                    let (sin, cos) = angle.sin_cos();
                    model.sample([0.57 * cos, 0.57 * sin, 0.0])
                })
                .collect();
            let dust_peak = samples.iter().map(|sample| sample.dust).fold(0.0, f32::max);
            let gas_peak = samples
                .iter()
                .map(|sample| sample.gas[0])
                .fold(0.0, f32::max);
            let gaps = samples.iter().filter(|sample| {
                sample.dust < dust_peak * 0.025 && sample.gas[0] < gas_peak * 0.025
            });
            assert!(
                dust_peak > 0.65 && gas_peak > 0.07,
                "{seed:?} {:?}: {dust_peak}, {gas_peak}",
                recipe.family
            );
            assert!(
                gaps.count() > 59,
                "{seed:?} {:?} has inter-arm gas/dust haze",
                recipe.family
            );
            assert!(samples.iter().all(|sample| sample.stars[0] > 0.018));
            let upper = model.sample([0.50, 0.29, 0.27]);
            assert_eq!(upper.gas, [0.0; 3]);
            assert_eq!(upper.dust, 0.0);
        }
    }
}

#[test]
fn barred_spiral_roots_two_arms_on_a_distinct_stellar_bar() {
    let model = compile(&Recipe::barred_spiral("bar", 87)).unwrap();
    let start = model.arm_point(0, 0.0).unwrap();
    let opposite = model.arm_point(1, 0.0).unwrap();
    assert!((start[0] + opposite[0]).abs() < 1e-6);
    assert!((start[1] + opposite[1]).abs() < 1e-6);
    let bar = model.sample([start[0] * 0.62, start[1] * 0.62, 0.0]);
    let inter_bar = model.sample([-start[1] * 0.62, start[0] * 0.62, 0.0]);
    assert!(bar.stars[0] > inter_bar.stars[0] * 2.0);

    let spiral = compile(&Recipe::spiral("normal", 87)).unwrap();
    let no_bar = spiral.sample([start[0] * 0.62, start[1] * 0.62, 0.0]);
    assert!(bar.stars[0] > no_bar.stars[0] * 2.0);
}

#[test]
fn the_skeleton_tapers_toward_distinct_outer_tips_and_bends_out_of_plane() {
    let model = compile(&Recipe::spiral("warped", 219)).unwrap();
    for arm in 0..model.arm_count() {
        let root = model.arm_point(arm, 0.0).unwrap();
        let body = model.arm_point(arm, 0.44).unwrap();
        let tip = model.arm_point(arm, 1.0).unwrap();
        let radius = |point: [f32; 3]| point[0].hypot(point[1]);
        assert!(radius(root) < radius(body) && radius(body) < radius(tip));
        assert!(tip[2].abs() > 0.002);
        assert!(model.sample(body).stars[2] > model.sample(tip).stars[2] * 5.0);
    }
    assert_ne!(model.arm_point(0, 1.0), model.arm_point(1, 1.0));
    for point in [
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [f32::NAN, 1.0, 1.0],
        [1.01, 0.0, 0.0],
    ] {
        assert_eq!(model.sample(point), Sample::default());
    }
}

#[test]
fn optical_coefficients_stay_finite_at_extreme_valid_settings() {
    let mut recipe = Recipe::spiral("stress-limit", u64::MAX);
    recipe.shape.arms = 8;
    recipe.shape.pitch_degrees = 6.0;
    recipe.shape.disk_height = 0.008;
    recipe.shape.arm_width = 0.016;
    recipe.shape.bulge_radius = 0.45;
    recipe.shape.warp = 0.18;
    recipe.shape.asymmetry = 1.0;
    recipe.appearance.stellar_light = 16.0;
    recipe.appearance.arm_light = 16.0;
    recipe.appearance.gas_light = 16.0;
    recipe.appearance.dust_density = 64.0;
    let model = compile(&recipe).unwrap();
    for point in [
        [0.0; 3],
        [0.031, 0.15, 0.0],
        [-0.62, 0.41, 0.05],
        [0.9, 0.08, 0.07],
    ] {
        let Sample { stars, gas, dust } = model.sample(point);
        assert!(
            stars
                .into_iter()
                .chain(gas)
                .chain([dust])
                .all(|value| value.is_finite() && value >= 0.0)
        );
    }
}

#[test]
fn a_wide_tightly_wound_arm_does_not_wrap_dust_across_its_dark_side() {
    let mut recipe = Recipe::spiral("wide-tightly-wound", 164);
    recipe.shape.arms = 1;
    recipe.shape.pitch_degrees = 6.0;
    recipe.shape.arm_width = 0.16;
    recipe.shape.warp = 0.0;
    let model = compile(&recipe).unwrap();
    let [x, y, _] = model.arm_point(0, 0.53).unwrap();
    let warm = model.sample([x, y, 0.0]);
    for angle in [-0.0001_f32, 0.0001] {
        let (sine, cosine) = angle.sin_cos();
        let dark = model.sample([-x * cosine + y * sine, -y * cosine - x * sine, 0.0]);
        assert_eq!(dark.dust, 0.0);
        assert_eq!(dark.gas, [0.0; 3]);
        assert!(dark.stars[2] < warm.stars[2] * 0.3);
    }
}

#[test]
fn recipes_validate_and_preserve_every_seed_bit_on_exchange() {
    let mut recipe = Recipe::spiral("exchange", u64::MAX);
    let serialized = serde_json::to_string(&recipe).unwrap();
    assert!(serialized.contains(r#""seed":"ffffffffffffffff""#));
    let reopened: Recipe = serde_json::from_str(&serialized).unwrap();
    assert_eq!(reopened, recipe);
    assert!(
        serde_json::from_str::<Recipe>(&serialized.replace("ffffffffffffffff", "FFFFFFFFFFFFFFFF"))
            .is_err()
    );
    assert!(serde_json::from_str::<Recipe>(&serialized.replace("ffffffffffffffff", "ff")).is_err());

    recipe.shape.pitch_degrees = f32::NAN;
    assert_eq!(recipe.validate().unwrap_err().field, "shape.pitch_degrees");
    recipe.shape.pitch_degrees = 9.0;
    recipe.appearance.gas_color[0] = f32::INFINITY;
    assert_eq!(recipe.validate().unwrap_err().field, "appearance.gas_color");
    recipe.appearance.gas_color[0] = 0.1;
    recipe.id = "nested/example".into();
    assert_eq!(recipe.validate().unwrap_err().field, "id");
}

#[test]
fn analytic_motion_uses_absolute_time_and_optional_end_effects() {
    let mut recipe = Recipe::spiral("motion", 19);
    assert_eq!(recipe.motion.pose_at(2e9).intensity, 1.0);
    recipe.motion.orbit_radius_light_years = 100.0;
    recipe.motion.orbit_period_seconds = 18.0;
    recipe.motion.phase_radians = 0.2;
    recipe.motion.duration_seconds = 18.0;
    recipe.motion.fade_in_seconds = 2.0;
    recipe.motion.fade_out_seconds = 4.0;
    recipe.validate().unwrap();
    let motion = recipe.motion;
    let poses = [
        (0.0, 0.0),
        (1.0, 0.5),
        (2.0, 1.0),
        (14.0, 1.0),
        (16.0, 0.5),
        (18.0, 0.0),
        (400.0, 0.0),
    ];
    for (time, intensity) in poses.into_iter().rev() {
        assert_eq!(motion.pose_at(time).intensity, intensity);
    }
    assert_eq!(motion.pose_at(0.0).orbit_offset_light_years, [0.0; 3]);
    assert_eq!(motion.pose_at(18.0).orbit_offset_light_years, [0.0; 3]);
    assert_ne!(motion.pose_at(4.5).orbit_offset_light_years, [0.0; 3]);
    assert_ne!(
        motion.pose_at(4.5).rotation_radians,
        motion.pose_at(0.0).rotation_radians
    );
    assert!(motion.pose_at(f64::MAX).rotation_radians.is_finite());
    assert_eq!(motion.pose_at(f64::NAN), motion.pose_at(0.0));
    let mut invalid = Recipe::spiral("overlap", 3);
    invalid.motion.fade_in_seconds = 12.0;
    invalid.motion.fade_out_seconds = 11.0;
    assert_eq!(compile(&invalid).unwrap_err().field, "motion");
}

#[test]
fn elliptical_is_a_smooth_triaxial_stellar_population() {
    let recipe = Recipe::elliptical("spheroid", 76);
    let model = compile(&recipe).unwrap();
    assert_eq!(model.arm_count(), 0);
    assert_eq!(model.star_count(), 0);
    assert!(model.arm_point(0, 0.4).is_none());
    let core = model.sample([0.0; 3]);
    let plane = model.sample([0.0, 0.20, 0.0]);
    let height = model.sample([0.0, 0.0, 0.20]);
    let outer = model.sample([0.0, 0.64, 0.0]);
    assert!(core.stars[0] > plane.stars[0] * 4.0);
    assert!(plane.stars[0] > height.stars[0]);
    assert!(plane.stars[0] > outer.stars[0]);
    for sample in [core, plane, height, outer] {
        assert_eq!(sample.gas, [0.0; 3]);
        assert_eq!(sample.dust, 0.0);
    }

    let mut flatter = recipe.clone();
    if let Some(Profile::Elliptical { thickness, .. }) = &mut flatter.profile {
        *thickness = 0.28;
    }
    let flatter = compile(&flatter).unwrap();
    assert!(flatter.sample([0.0, 0.0, 0.20]).stars[0] < height.stars[0]);
    assert_eq!(flatter.sample([0.0, 0.20, 0.0]), plane);
}

#[test]
fn globular_clusters_preserve_three_dimensional_stars_and_spectral_diversity() {
    let mut recipe = Recipe::globular_cluster("globular", 41760);
    let model = compile(&recipe).unwrap();
    let mut core = 0;
    let mut warm = 0;
    let mut cool = 0;
    for index in 0..model.star_count() {
        let star = model.star(index).unwrap();
        let radius = star
            .position
            .iter()
            .map(|axis| axis.powi(2))
            .sum::<f32>()
            .sqrt();
        assert!(radius <= 0.91);
        assert!(star.temperature_kelvin.is_finite());
        assert!(star.radiance.iter().all(|&channel| channel > 0.0));
        assert!((0.0077..=0.014).contains(&star.kernel_sigma));
        core += usize::from(radius < 0.33);
        warm += usize::from(star.radiance[0] > star.radiance[2] * 1.15);
        cool += usize::from(star.radiance[2] > star.radiance[0] * 1.15);
    }
    assert_eq!(model.star_count(), 640);
    assert!(model.star(model.star_count()).is_none());
    assert!(core > model.star_count() / 2);
    assert!(warm > 100 && cool > 8);
    let star = model.star(51).unwrap();
    let local = model.sample(star.position);
    assert!(local.stars[0] >= star.radiance[0]);
    assert!(star.flux()[0] > 0.0 && star.flux()[0] < star.radiance[0]);
    let unresolved = model.diffuse_sample(star.position);
    assert!(unresolved.stars[0] > 0.0 && unresolved.stars[0] < local.stars[0] * 0.1);
    assert!(model.diffuse_sample([0.0; 3]).stars[0] > unresolved.stars[0]);
    assert_eq!(local.gas, [0.0; 3]);
    assert_eq!(local.dust, 0.0);

    if let Some(Profile::GlobularCluster {
        stars,
        temperature_scale,
        ..
    }) = &mut recipe.profile
    {
        *stars = 800;
        *temperature_scale = 1.13;
    }
    let expanded = compile(&recipe).unwrap();
    assert_eq!(expanded.star_count(), 800);
    let hotter = expanded.star(51).unwrap();
    assert_eq!(hotter.position, star.position);
    assert!(hotter.temperature_kelvin > star.temperature_kelvin);
}

#[test]
fn additional_families_require_their_typed_profiles_and_preserve_them_on_exchange() {
    let mut ellipse = Recipe::elliptical("star-spheroid", 79);
    let globular = Recipe::globular_cluster("old-cluster", 1260);
    for recipe in [&ellipse, &globular] {
        let serialized = serde_json::to_string(recipe).unwrap();
        let reopened: Recipe = serde_json::from_str(&serialized).unwrap();
        assert_eq!(&reopened, recipe);
        let formation = compile(recipe).unwrap();
        let recreated = compile(&reopened).unwrap();
        assert_eq!(
            formation.sample([0.12, -0.07, 0.043]),
            recreated.sample([0.12, -0.07, 0.043])
        );
    }
    ellipse.profile = globular.profile;
    assert_eq!(ellipse.validate().unwrap_err().field, "profile");
    ellipse.profile = None;
    assert_eq!(ellipse.validate().unwrap_err().field, "profile");
}

#[test]
fn photosphere_occludes_background_with_the_expected_limb_law() {
    let mut recipe = Recipe::star("quiet-disk", 0x564f_934a_7bca_9ea9);
    if let Some(Profile::Star {
        granulation,
        activity,
        ..
    }) = &mut recipe.profile
    {
        *granulation = 0.0;
        *activity = 0.0;
    }
    let compiled = compile(&recipe).unwrap();
    let photosphere = compiled.photosphere().unwrap();
    let center = photosphere
        .trace([0.0, 0.0, 3.0], [0.0, 0.0, -2.0])
        .unwrap();
    let shoulder = photosphere
        .trace([0.8, 0.0, 3.0], [0.0, 0.0, -1.0])
        .unwrap();
    assert!((photosphere.limb_response(0.6) - 0.752).abs() < 1e-6);
    for channel in 0..3 {
        assert!(center[channel] > 0.0);
        assert!(
            (shoulder[channel] / center[channel] - photosphere.limb_response(0.6)).abs() < 1e-6
        );
    }
    assert!(
        photosphere
            .trace([1.01, 0.0, 3.0], [0.0, 0.0, -1.0])
            .is_none()
    );
    assert!(
        photosphere
            .trace([0.0, 0.0, 3.0], [0.0, 0.0, 1.0])
            .is_none()
    );
    assert!(photosphere.trace([0.0, 0.0, 3.0], [0.0; 3]).is_none());
    assert_eq!(compiled.arm_count(), 0);
    assert_eq!(compiled.star_count(), 0);
    assert_eq!(compiled.diffuse_sample([0.0; 3]), Sample::default());
}

#[test]
fn stellar_temperature_sets_chromaticity_and_mutes_convection_for_hot_stars() {
    let recipe = |temperature_kelvin| {
        let mut recipe = Recipe::star("compare-temperature", 471);
        recipe.profile = Some(Profile::Star {
            temperature_kelvin,
            limb_darkening: 0.62,
            granulation: 1.0,
            activity: 0.0,
        });
        compile(&recipe).unwrap()
    };
    let cool = recipe(3_100.0);
    let quiet = recipe(5_772.0);
    let hot = recipe(19_800.0);
    let reflect =
        |model: &super::Formation| model.photosphere().unwrap().surface([0.0, 0.0, 1.0], 1.0);
    let [red, _, blue] = reflect(&cool);
    assert!(red > 1.8 * blue);
    let [red, _, blue] = reflect(&quiet);
    assert!(red > blue && red < 1.3 * blue);
    let [red, _, blue] = reflect(&hot);
    assert!(blue > 1.3 * red);
    let spread = |model: &super::Formation, strongest| {
        let surface = model.photosphere().unwrap();
        let mut range = [f32::INFINITY, 0.0_f32];
        for index in 0..144 {
            let azimuth = index as f32 * TAU / 144.0;
            let (sin, cos) = azimuth.sin_cos();
            let sample = surface.surface([cos, sin, 0.0], 1.0)[strongest];
            range[0] = range[0].min(sample);
            range[1] = range[1].max(sample);
        }
        range[1] - range[0]
    };
    assert!(spread(&quiet, 0) > 0.10);
    assert!(spread(&hot, 2) < 0.025);
}

#[test]
fn local_activity_darkens_sparse_seeded_regions_without_a_false_emission_cloud() {
    let recipe = |seed, activity| {
        let mut recipe = Recipe::star("active-disk", seed);
        recipe.profile = Some(Profile::Star {
            temperature_kelvin: 5_772.0,
            limb_darkening: 0.62,
            granulation: 0.0,
            activity,
        });
        compile(&recipe).unwrap()
    };
    let quiet = recipe(137, 0.0);
    let active = recipe(137, 0.95);
    let other = recipe(138, 0.95);
    let quiet = quiet.photosphere().unwrap().surface([1.0, 0.0, 0.0], 1.0)[0];
    let active = active.photosphere().unwrap();
    let other = other.photosphere().unwrap();
    let mut dark = 0;
    let mut unchanged = 0;
    let mut distinct = false;
    for latitude in -48..=48 {
        let (up, planar) = (latitude as f32 * 0.012).sin_cos();
        for longitude in 0..512 {
            let (sin, cos) = (longitude as f32 * TAU / 512.0).sin_cos();
            let normal = [planar * cos, planar * sin, up];
            let sample = active.surface(normal, 1.0)[0];
            assert!(sample <= quiet);
            dark += usize::from(sample < quiet * 0.48);
            unchanged += usize::from(sample == quiet);
            distinct |= sample != other.surface(normal, 1.0)[0];
        }
    }
    assert!(dark > 10 && unchanged > 47_000 && distinct);
}

#[test]
fn star_recipes_retain_their_physical_radius_seed_and_generator_revision() {
    let mut recipe = Recipe::star("stellar-radius", u64::MAX - 7);
    assert_eq!(recipe.family, Family::Star);
    assert_eq!(recipe.scale_light_years, SOLAR_RADIUS_LIGHT_YEARS);
    assert_eq!(recipe.generator_revision, GENERATOR_REVISION);
    let serialized = serde_json::to_string(&recipe).unwrap();
    let reopened: Recipe = serde_json::from_str(&serialized).unwrap();
    assert_eq!(reopened, recipe);
    recipe.generator_revision = 1;
    assert_eq!(recipe.validate().unwrap_err().field, "generator_revision");
    recipe.generator_revision = GENERATOR_REVISION;
    recipe.scale_light_years = 0.5;
    assert_eq!(recipe.validate().unwrap_err().field, "scale_light_years");

    let spiral = Recipe::spiral("legacy-model", 71);
    let encoded = serde_json::to_string(&spiral).unwrap();
    let restored: Recipe =
        serde_json::from_str(&encoded.replace("\"generator_revision\":2,", "")).unwrap();
    assert_eq!(restored.generator_revision, 1);
    restored.validate().unwrap();
}
