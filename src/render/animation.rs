use std::time::Duration;

/// A layer property the backend can animate on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // Part of the render vocabulary; not every variant is used by a component yet.
pub enum AnimatedProperty {
    OffsetX,
    OffsetY,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    Linear,
    EaseInCubic,
    EaseOutQuad,
    EaseOutCubic,
    EaseInOut,
}

impl Easing {
    /// Coefficients `[c0, c1, c2, c3]` of the progress `c0 + c1·u + c2·u² + c3·u³` for `u` in `[0, 1]`.
    /// Cubic polynomials are what DirectComposition evaluates natively, and any other backend can
    /// sample them itself.
    pub fn cubic(self) -> [f32; 4] {
        match self {
            Easing::Linear => [0.0, 1.0, 0.0, 0.0],
            Easing::EaseInCubic => [0.0, 0.0, 0.0, 1.0],
            // 1 − (1 − u)²
            Easing::EaseOutQuad => [0.0, 2.0, -1.0, 0.0],
            // 1 − (1 − u)³
            Easing::EaseOutCubic => [0.0, 3.0, -3.0, 1.0],
            // 3u² − 2u³: starts and ends gently.
            Easing::EaseInOut => [0.0, 0.0, 3.0, -2.0],
        }
    }
}

/// An animation described without saying who runs it: DirectComposition hands it to DWM,
/// another backend could interpolate it frame by frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    pub property: AnimatedProperty,
    pub from: f32,
    pub to: f32,
    pub duration: Duration,
    pub easing: Easing,
}

impl Animation {
    /// Where the property is `elapsed` after the start: `to` once the animation is over.
    pub fn value(&self, elapsed: Duration) -> f32 {
        if elapsed >= self.duration {
            return self.to;
        }
        let u = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        let [c0, c1, c2, c3] = self.easing.cubic();
        self.from + (self.to - self.from) * (c0 + c1 * u + c2 * u * u + c3 * u * u * u)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_goes_from_start_to_end() {
        let animation = Animation {
            property: AnimatedProperty::OffsetY,
            from: 10.0,
            to: 50.0,
            duration: Duration::from_millis(100),
            easing: Easing::Linear,
        };
        assert_eq!(animation.value(Duration::ZERO), 10.0);
        assert_eq!(animation.value(Duration::from_millis(25)), 20.0);
        assert_eq!(animation.value(Duration::from_secs(1)), 50.0);
        let instant = Animation {
            duration: Duration::ZERO,
            ..animation
        };
        assert_eq!(instant.value(Duration::ZERO), 50.0);
    }

    fn progress(easing: Easing, u: f32) -> f32 {
        let [c0, c1, c2, c3] = easing.cubic();
        c0 + c1 * u + c2 * u * u + c3 * u * u * u
    }

    #[test]
    fn easings_start_at_zero_and_end_at_one() {
        for easing in [
            Easing::Linear,
            Easing::EaseInCubic,
            Easing::EaseOutQuad,
            Easing::EaseOutCubic,
            Easing::EaseInOut,
        ] {
            assert_eq!(progress(easing, 0.0), 0.0, "{easing:?}");
            assert!((progress(easing, 1.0) - 1.0).abs() < 1e-6, "{easing:?}");
        }
    }

    #[test]
    fn ease_out_is_ahead_of_linear_and_monotonic() {
        let mut previous = 0.0;
        for step in 1..=10 {
            let u = step as f32 / 10.0;
            let p = progress(Easing::EaseOutCubic, u);
            assert!(p >= previous);
            assert!(p >= progress(Easing::Linear, u) - 1e-6);
            previous = p;
        }
    }
}
