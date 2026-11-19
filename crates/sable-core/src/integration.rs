//! Opt-in integration profile: extra substeps and explicit damping.
//!
//! [`SableWorld`](crate::SableWorld) ships Rapier 0.36's default scheme: one
//! fixed step per [`advance`](crate::SableWorld::advance) call, Rapier's own
//! staged solver subdividing it internally, and Rapier's implicit per-substep
//! damping `v / (1 + d·h)`.
//!
//! The Java Sable runtime measured by the oracle advances at 20 Hz and applies
//! damping **explicitly** once per tick, `v ← v·(1 − d·dt) + g·dt`. Replaying
//! that recurrence on a 60 Hz Rapier world needs two changes that the frozen
//! [`StepConfig`](cogtopia_physics_api::StepConfig) cannot express:
//!
//! * the damping must be taken out of Rapier and applied by [`SableWorld`] once
//!   per tick, before the integration, with the body's
//!   [`BodyDesc`](cogtopia_physics_api::BodyDesc) coefficient;
//! * the tick may be split into several internal Rapier steps.
//!
//! [`IntegrationProfile`] carries exactly those two knobs. It is **opt-in**:
//! [`IntegrationProfile::default`] reproduces the shipped behaviour bit for
//! bit, and [`SableWorld::new`](crate::SableWorld::new) always starts on that
//! default. `StepConfig` is untouched, so no caller's struct literal changes.
//!
//! # What the profile does not change
//!
//! Damping coefficients stay in `BodyDesc`, so snapshots and
//! [`restore`](cogtopia_physics_api::PhysicsWorld::restore) keep the values the
//! body was spawned with; only Rapier's copy is zeroed while explicit damping
//! is active. Body order, sleep behaviour, forces and the contract API are
//! unchanged.

use serde::{Deserialize, Serialize};

/// Fewest internal Rapier steps a tick may be split into.
pub const MIN_SUBSTEPS: u32 = 1;

/// Most internal Rapier steps a tick may be split into.
///
/// Eight is the ceiling the workstream report budgeted: beyond it the extra
/// cost buys less than the `f32` position quantum at `y = 3000 m`.
pub const MAX_SUBSTEPS: u32 = 8;

/// Opt-in integration scheme for [`SableWorld`](crate::SableWorld).
///
/// The default value (`substeps: 1`, `explicit_damping: false`) is the shipped
/// behaviour and is bit-identical to it. Any other value is a deliberate
/// change of the integrator, for parity work only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationProfile {
    /// Internal Rapier steps per fixed tick, clamped to
    /// [`MIN_SUBSTEPS`]..=[`MAX_SUBSTEPS`] when installed on a world.
    ///
    /// Each internal step advances `dt_tick / substeps` seconds. Rapier
    /// subdivides that again by its own `num_solver_iterations`, so the
    /// effective position-integration step is `dt_tick / (substeps · 4)`.
    pub substeps: u32,
    /// When true, Rapier body damping is set to zero and the world applies
    /// `v ← v·(1 − d·dt_tick)` to every awake dynamic body once per tick,
    /// before the internal steps, using that body's `BodyDesc` damping.
    ///
    /// When false, Rapier applies its implicit damping `v / (1 + d·h)`.
    pub explicit_damping: bool,
}

impl Default for IntegrationProfile {
    /// The shipped scheme: one Rapier step per tick, Rapier damping.
    fn default() -> Self {
        Self {
            substeps: 1,
            explicit_damping: false,
        }
    }
}

impl IntegrationProfile {
    /// Builds a profile. `substeps` is clamped to
    /// [`MIN_SUBSTEPS`]..=[`MAX_SUBSTEPS`].
    pub fn new(substeps: u32, explicit_damping: bool) -> Self {
        Self {
            substeps: substeps.clamp(MIN_SUBSTEPS, MAX_SUBSTEPS),
            explicit_damping,
        }
    }

    /// Whether this profile is the shipped default.
    pub fn is_default(self) -> bool {
        self.substeps == 1 && !self.explicit_damping
    }

    /// The profile with `substeps` clamped into its supported range.
    pub fn clamped(self) -> Self {
        Self::new(self.substeps, self.explicit_damping)
    }

    /// Length of one internal Rapier step for a tick of `tick_dt` seconds.
    ///
    /// Returns 0 for a non-finite or non-positive `tick_dt`.
    pub fn internal_dt(self, tick_dt: f64) -> f64 {
        if !tick_dt.is_finite() || tick_dt <= 0.0 {
            return 0.0;
        }
        tick_dt / f64::from(self.clamped().substeps)
    }

    /// The explicit damping factor `1 − d·tick_dt`, clamped to `[0, 1]`.
    ///
    /// Only meaningful when [`Self::explicit_damping`] is true. A non-finite
    /// or negative `damping_per_s`, or a non-finite `tick_dt`, yields 1.0
    /// (no damping) so a caller cannot turn a bad number into a velocity
    /// reversal.
    pub fn damping_factor(self, damping_per_s: f64, tick_dt: f64) -> f64 {
        if !damping_per_s.is_finite() || damping_per_s < 0.0 || !tick_dt.is_finite() {
            return 1.0;
        }
        (1.0 - damping_per_s * tick_dt).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_the_shipped_scheme() {
        let profile = IntegrationProfile::default();
        assert_eq!(profile.substeps, 1);
        assert!(!profile.explicit_damping);
        assert!(profile.is_default());
        assert_eq!(profile, IntegrationProfile::new(1, false));
    }

    #[test]
    fn substeps_are_clamped_to_the_supported_range() {
        assert_eq!(IntegrationProfile::new(0, true).substeps, MIN_SUBSTEPS);
        assert_eq!(IntegrationProfile::new(99, true).substeps, MAX_SUBSTEPS);
        assert_eq!(
            IntegrationProfile {
                substeps: 0,
                explicit_damping: false
            }
            .clamped()
            .substeps,
            1
        );
    }

    #[test]
    fn internal_dt_splits_the_tick() {
        let profile = IntegrationProfile::new(4, true);
        assert!((profile.internal_dt(1.0 / 60.0) - 1.0 / 240.0).abs() < 1e-15);
        assert_eq!(profile.internal_dt(0.0), 0.0);
        assert_eq!(profile.internal_dt(f64::NAN), 0.0);
    }

    #[test]
    fn damping_factor_is_explicit_and_bounded() {
        let profile = IntegrationProfile::new(1, true);
        let factor = profile.damping_factor(0.08962, 1.0 / 60.0);
        assert!((factor - (1.0 - 0.08962 / 60.0)).abs() < 1e-12);
        assert_eq!(profile.damping_factor(1_000.0, 1.0), 0.0);
        assert_eq!(profile.damping_factor(-1.0, 0.1), 1.0);
        assert_eq!(profile.damping_factor(f64::NAN, 0.1), 1.0);
    }
}
