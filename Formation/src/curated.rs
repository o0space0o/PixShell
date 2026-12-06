//! Repeatable formation studies available offline in PixShell.

use crate::{DeepField, FormatError, Profile, Recipe};

pub fn library() -> Result<DeepField, FormatError> {
    let spiral = Recipe::spiral("whirlpool-study", 0x023f_5270_e756_bd21);
    let barred = Recipe::barred_spiral("barred-spiral-study", 0x5d1a_2617_a829_330b);
    let elliptical = Recipe::elliptical("elliptical-study", 0x87fa_3638_92e4_401b);
    let cluster = Recipe::globular_cluster("hercules-study", 0x6ab5_1923_d6f2_2bb1);
    let sun = Recipe::star("solar-photosphere", 0x431d_7a29_b50f_26ac);
    let mut cool = Recipe::star("cool-dwarf-photosphere", 0x72ad_0d8c_5ec2_0fea);
    cool.scale_light_years = 2.45e-8;
    cool.profile = Some(Profile::Star {
        temperature_kelvin: 3_400.0,
        limb_darkening: 0.69,
        granulation: 0.52,
        activity: 0.68,
    });
    let mut hot = Recipe::star("hot-blue-photosphere", 0x9e76_43c0_ad7e_808c);
    hot.scale_light_years = 2.9e-7;
    hot.profile = Some(Profile::Star {
        temperature_kelvin: 17_000.0,
        limb_darkening: 0.36,
        granulation: 0.18,
        activity: 0.0,
    });
    let cloud = Recipe::cloud("emission-nebula-study", 0x7ae1_45c6_190d_7b55);
    DeepField::new(
        "PixShell formation studies",
        vec![spiral, barred, elliptical, cluster, sun, cool, hot, cloud],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offline_library_covers_every_supported_family() {
        let library = library().unwrap();
        for &family in crate::SUPPORTED_FAMILIES {
            assert!(
                library
                    .formations
                    .iter()
                    .any(|recipe| recipe.family == family)
            );
        }
        assert_eq!(
            library,
            DeepField::from_bytes(&library.to_bytes().unwrap()).unwrap()
        );
    }
}
