//! Pixel-area response of the optical detector, kept in sync with Stellar.hlsl.

pub(crate) const SUPPORT: f32 = 3.0;

pub(crate) fn weight(delta: f32, sigma: f32, response: f32) -> f32 {
    let gaussian = |delta: f32| {
        let normalized = delta / sigma;
        (-0.5 * normalized * normalized).exp()
    };
    if response == 0.0 {
        return gaussian(delta);
    }
    let distance = delta.abs();
    let inverse = std::f32::consts::FRAC_1_SQRT_2 / sigma;
    let upper = error_function((distance + 0.5) * inverse);
    let lower = error_function((distance - 0.5) * inverse);
    let integrated = 1.253_314_1 * sigma * (upper - lower).max(0.0);
    let centered = if response == 1.0 || distance > SUPPORT * sigma {
        0.0
    } else {
        gaussian(distance) * (1.0 - response)
    };
    centered + integrated * response
}

/// Abramowitz and Stegun 7.1.26. The shader uses the same coefficients.
fn error_function(x: f32) -> f32 {
    let squared = x * x;
    let t = (1.0 + 0.327_591_1 * x.abs()).recip();
    let polynomial = ((((1.061_405_4 * t - 1.453_152_1) * t + 1.421_413_8) * t - 0.284_496_72) * t
        + 0.254_829_6)
        * t;
    (1.0 - polynomial * (-squared).exp()).copysign(x)
}
