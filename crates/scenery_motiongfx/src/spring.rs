//! Spring settings and presets, re-exported from core. Pass one to
//! [`Animation::spring`](crate::Animation::spring) to animate a change with
//! a spring instead of a tween:
//! `circle.scale().to(1.5).spring(presets::BOUNCY)`.
pub use motiongfx::spring::{
    Spring, SpringCurve, SpringError, SpringSample, SpringValue,
    presets,
};

/// Spring curves prepared while compiling, shared by every action with the
/// same settings: preparing searches numerically for when a spring settles,
/// and scenes usually reuse a few settings across many objects.
///
/// Settings hold floats, so they compare but don't hash: the most recently
/// used ones are kept and scanned, at most [`Self::CAPACITY`], so a scene
/// with many distinct springs doesn't pay for a long scan.
#[derive(Default)]
pub(crate) struct SpringCurves {
    /// Most recently prepared last.
    recent: Vec<(Spring, SpringCurve)>,
}

impl SpringCurves {
    const CAPACITY: usize = 16;

    /// The curve for `spring`, prepared once per distinct settings.
    ///
    /// # Errors
    ///
    /// If `spring`'s settings are invalid; see [`Spring::prepare`].
    pub(crate) fn prepare(
        &mut self,
        spring: Spring,
    ) -> Result<SpringCurve, SpringError> {
        if let Some(&(_, curve)) = self
            .recent
            .iter()
            .rev()
            .find(|(known, _)| *known == spring)
        {
            return Ok(curve);
        }
        let curve = spring.prepare()?;
        if self.recent.len() == Self::CAPACITY {
            self.recent.remove(0);
        }
        self.recent.push((spring, curve));
        Ok(curve)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_settings_share_one_curve() {
        let mut springs = SpringCurves::default();
        let settings = Spring::physical(100.0).bounce(0.7).into();
        let first = springs.prepare(settings).unwrap();
        assert_eq!(springs.prepare(settings).unwrap(), first);
        assert_eq!(springs.recent.len(), 1);
        assert_eq!(first, settings.prepare().unwrap());
    }

    #[test]
    fn only_recent_settings_are_kept() {
        let mut springs = SpringCurves::default();
        for stiffness in 1..=40 {
            let settings =
                Spring::physical(f64::from(stiffness)).into();
            springs.prepare(settings).unwrap();
        }
        assert_eq!(springs.recent.len(), SpringCurves::CAPACITY);
    }

    #[test]
    fn invalid_settings_fail_every_time() {
        let mut springs = SpringCurves::default();
        let settings = Spring::physical(0.0).into();
        assert!(springs.prepare(settings).is_err());
        assert!(springs.prepare(settings).is_err());
        assert!(springs.recent.is_empty());
    }
}
