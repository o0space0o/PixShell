use crate::render::ProjectedStar;

/// Moves a rendered menu's own emitters along individual paths to the dial.
pub(super) fn collapse(
    particles: &mut Vec<ProjectedStar>,
    start: usize,
    anchor: [f32; 2],
    scale: f32,
    progress: f32,
) {
    if progress >= 1.0 {
        return;
    }
    if progress <= 0.0 {
        particles.truncate(start);
        return;
    }
    let openness = progress * progress * (3.0 - 2.0 * progress);
    let [cx, cy] = anchor.map(|coordinate| coordinate * scale);
    for (index, particle) in particles[start..].iter_mut().enumerate() {
        let [x, y] = particle.center;
        let [dx, dy] = [x - cx, y - cy];
        let distance = dx.hypot(dy) / scale;
        let lane = (index.wrapping_mul(71) % 29) as f32 / 28.0;
        let twist = (1.0 - openness) * (0.25 + 1.4 * distance / (distance + 145.0));
        let (sin, cos) = (twist * (0.65 + 0.70 * lane)).sin_cos();
        let reach = openness * (1.0 + (lane - 0.5) * 0.3 * (1.0 - openness));
        particle.center = [
            cx + (dx * cos - dy * sin) * reach,
            cy + (dx * sin + dy * cos) * reach,
        ];
        let intensity = reach * reach.sqrt();
        particle.color = particle.color.map(|channel| channel * intensity);
    }
}
