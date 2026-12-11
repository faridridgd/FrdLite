//! Page zoom steps (same steps as Chromium browsers).

const STEPS: [f64; 15] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 3.0, 5.0,
];

fn nearest(current: f64) -> usize {
    let mut best = 0;
    for (i, s) in STEPS.iter().enumerate() {
        if (s - current).abs() < (STEPS[best] - current).abs() {
            best = i;
        }
    }
    best
}

/// Next larger step.
pub fn zoom_in(current: f64) -> f64 {
    let i = nearest(current);
    if STEPS[i] > current + 1e-6 {
        STEPS[i]
    } else {
        STEPS[(i + 1).min(STEPS.len() - 1)]
    }
}

/// Next smaller step.
pub fn zoom_out(current: f64) -> f64 {
    let i = nearest(current);
    if STEPS[i] < current - 1e-6 {
        STEPS[i]
    } else {
        STEPS[i.saturating_sub(1)]
    }
}

pub fn percent(factor: f64) -> u32 {
    (factor * 100.0).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps() {
        assert_eq!(zoom_in(1.0), 1.1);
        assert_eq!(zoom_out(1.0), 0.9);
        assert_eq!(zoom_in(1.1), 1.25);
        assert_eq!(zoom_out(1.25), 1.1);
        assert_eq!(zoom_in(5.0), 5.0);
        assert_eq!(zoom_out(0.25), 0.25);
        assert_eq!(zoom_in(1.05), 1.1);
        assert_eq!(zoom_out(1.05), 1.0);
        assert_eq!(percent(1.1), 110);
    }
}
