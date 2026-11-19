//! Angle servo on the free twist axis of a hinge.
//!
//! [`HingeMotor`] is the Rust counterpart of the `setMotor` call that
//! Simulated's swivel bearing makes on a Sable rotary constraint: a target
//! angle, a stiffness in `1/s²`, a damping in `1/s` and a torque cap in `N·m`.
//! It is deliberately **additive**: [`ConstraintSpec`](crate::ConstraintSpec)
//! and [`ConstraintSolver`](crate::ConstraintSolver) are unchanged, and the
//! motor is applied by [`Assembly::step`](crate::Assembly::step) **after** the
//! constraint solve.
//!
//! # Model
//!
//! A hinge leaves the twist about its body-A-local `axis` free; the solver
//! writes no row for it. For one motor on that hinge:
//!
//! ```text
//! axis_world = normalize(q_a * axis_local)
//! q_rel      = q_a⁻¹ * q_b
//! angle      = wrap_to_pi(2 * atan2(dot(q_rel.xyz, axis_local), q_rel.w))
//! omega      = (ω_b - ω_a) · axis_world
//! command    = k * (target_angle - angle) - d * omega          (1/s²)
//! torque     = clamp(I_eff * command, ±max_torque)             (N·m)
//! sink.apply_torque(b,  +torque * axis_world)
//! sink.apply_torque(a,  -torque * axis_world)
//! ```
//!
//! `I_eff = 1 / (1/I_a + 1/I_b)` is the reduced scalar inertia about the axis,
//! using the same per-body inertias as the solver
//! ([`ConstraintSolver::set_inertia`](crate::ConstraintSolver::set_inertia),
//! else `mass * radius_of_gyration²`). A body reported as
//! [`BodyKind::Static`](cogtopia_physics_api::BodyKind::Static) or
//! [`BodyKind::Kinematic`](cogtopia_physics_api::BodyKind::Kinematic) by
//! [`ForceSink::body_kind`](cogtopia_physics_api::ForceSink::body_kind)
//! contributes a zero inverse inertia even when its descriptor mass is real, so
//! a hinge between a static body and a dynamic one uses the dynamic body's
//! inertia. The inertia factor is what makes `k` an **angular acceleration per
//! radian**: Java configures the servo with `k * I` in N·m, so the closed-loop
//! acceleration stays `α = k * Δθ` and the response does not depend on the
//! driven mass, as measured in the oracle.
//!
//! # Sign convention
//!
//! Positive `target_angle`, positive `angle` and positive `omega` all mean body
//! B rotating counter-clockwise about `axis_world`, i.e. increasing the twist
//! of `q_a⁻¹ * q_b` about the body-A-local hinge axis. The motor applies
//! `+torque * axis_world` to B and the opposite torque to A: a pure couple, no
//! net force and no net angular momentum. A static body receives nothing.
//!
//! The measured angle is normalized to `[-π, π]`; `target_angle` is used as
//! given, so a target outside that range drives toward the equivalent angle on
//! the long arc. Keep the target on the same branch as the measured twist.
//!
//! # What the motor does not do
//!
//! It drives **one** degree of freedom. The other five stay exactly as the
//! hinge describes them: three coincident-anchor translations and two swing
//! rotations are still soft `k/d` rows of the solver. The motor does not
//! replace the hinge, does not stiffen its blocked rows and does not create a
//! hard joint. Hinge `limits`, when present, keep applying: the limit row can
//! pull the twist back below or above the target.
//!
//! The torque is computed from the pose at the start of the step (explicit
//! servo), then clamped. A missing constraint, a constraint that is not a
//! hinge, a missing body, a non-finite body state or a non-finite motor value
//! produces no torque and never panics.

use std::f64::consts::{PI, TAU};

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

use crate::constraint::ConstraintId;

/// Default torque cap of a [`HingeMotor`], in newton-metres.
///
/// **This is a safety cap, not a physical limit.** It exists so a saturated or
/// runaway servo is always representable and can never produce a non-finite
/// torque; it is not the strength of a joint and it does not model a motor.
///
/// Ten meganewton-metres covers the worst load this test suite builds: a 2 t arm
/// on a 4 m lever with `k = 1600 s⁻²` and a 0.5 rad target asks for
/// `I_eff · k · Δθ = 1809.52 × 1600 × 0.5 ≈ 1.448 MN·m` on its first step. The
/// previous `1 MN·m` default silently clipped that demand. Lower the value on
/// the motor when saturation is the behaviour under test (`with_max_torque`).
pub const DEFAULT_MOTOR_MAX_TORQUE: f64 = 1.0e7;

/// Angle servo on the free twist axis of a hinge.
///
/// The constraint must be a [`ConstraintKind::Hinge`](crate::ConstraintKind);
/// the motor uses that hinge's body-A-local axis and its two bodies. A hinge
/// can carry at most one motor. All fields are plain data so a runtime
/// assembly can be serialized and restored.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HingeMotor {
    /// Hinge constraint driven by this motor.
    pub constraint: ConstraintId,
    /// Target twist about the hinge axis, in radians, signed.
    #[serde(default)]
    pub target_angle: f64,
    /// Position stiffness `k`, in `1/s²`.
    #[serde(default = "default_stiffness")]
    pub stiffness: f64,
    /// Velocity damping `d`, in `1/s`.
    #[serde(default = "default_damping")]
    pub damping: f64,
    /// Torque cap, in newton-metres. Must be finite and positive.
    #[serde(default = "default_max_torque")]
    pub max_torque: f64,
}

fn default_stiffness() -> f64 {
    crate::solver::SIMULATED_SWIVEL_STIFFNESS
}

fn default_damping() -> f64 {
    crate::solver::SIMULATED_SWIVEL_DAMPING
}

fn default_max_torque() -> f64 {
    DEFAULT_MOTOR_MAX_TORQUE
}

impl HingeMotor {
    /// Motor at `target_angle` with the measured swivel coefficients:
    /// `k = 1600 s⁻²`, `d = 40 s⁻¹`, `max_torque = 10 MN·m` (the safety cap,
    /// not a physical limit; see [`DEFAULT_MOTOR_MAX_TORQUE`]).
    pub fn new(constraint: ConstraintId, target_angle: f64) -> Self {
        Self {
            constraint,
            target_angle,
            stiffness: default_stiffness(),
            damping: default_damping(),
            max_torque: default_max_torque(),
        }
    }

    /// Override the target twist angle, in radians.
    pub fn with_target_angle(mut self, target_angle: f64) -> Self {
        self.target_angle = target_angle;
        self
    }

    /// Override the position stiffness `k`, in `1/s²`.
    pub fn with_stiffness(mut self, stiffness: f64) -> Self {
        self.stiffness = stiffness;
        self
    }

    /// Override the velocity damping `d`, in `1/s`.
    pub fn with_damping(mut self, damping: f64) -> Self {
        self.damping = damping;
        self
    }

    /// Override the torque cap, in newton-metres.
    pub fn with_max_torque(mut self, max_torque: f64) -> Self {
        self.max_torque = max_torque;
        self
    }

    /// Data usable by the assembly: finite target, non-negative finite `k` and
    /// `d`, and a positive finite torque cap.
    pub fn is_valid(&self) -> bool {
        self.target_angle.is_finite()
            && self.stiffness.is_finite()
            && self.stiffness >= 0.0
            && self.damping.is_finite()
            && self.damping >= 0.0
            && self.max_torque.is_finite()
            && self.max_torque > 0.0
    }

    /// Torque about the hinge axis for one step, in newton-metres.
    ///
    /// `effective_inertia` is `I_eff = 1 / (1/I_a + 1/I_b)` in kg·m²,
    /// `angle` the signed twist in radians and `angular_velocity` the relative
    /// axial speed `(ω_b - ω_a)·axis` in rad/s. Returns `0.0` when the motor or
    /// an input is not finite, or when `effective_inertia` is not positive (a
    /// pair of static bodies); otherwise the explicit servo torque clamped to
    /// `±max_torque`.
    pub fn torque(&self, effective_inertia: f64, angle: f64, angular_velocity: f64) -> f64 {
        if !self.is_valid()
            || !effective_inertia.is_finite()
            || effective_inertia <= 0.0
            || !angle.is_finite()
            || !angular_velocity.is_finite()
        {
            return 0.0;
        }
        let command =
            self.stiffness * (self.target_angle - angle) - self.damping * angular_velocity;
        let torque = effective_inertia * command;
        if torque.is_nan() {
            // Overflowed intermediate with an infinite command: no usable value.
            return 0.0;
        }
        torque.clamp(-self.max_torque, self.max_torque)
    }
}

/// Signed twist of `q_rel = q_a⁻¹ * q_b` about a body-A-local `axis`, in
/// radians, normalized to `[-π, π]`.
///
/// This is the exact projection [`HingeMotor`] drives; [`Assembly::hinge_angle`]
/// wraps it with a constraint lookup. The projection is taken on the axis
/// itself, so the axis must be unit length. A non-finite result maps to `0.0`
/// instead of a NaN.
///
/// [`Assembly::hinge_angle`]: crate::Assembly::hinge_angle
pub fn signed_twist(q_rel: DQuat, axis: DVec3) -> f64 {
    wrap_to_pi(2.0 * q_rel.xyz().dot(axis).atan2(q_rel.w))
}

/// Wrap an angle into `[-π, π]`. Non-finite input maps to `0.0`.
fn wrap_to_pi(angle: f64) -> f64 {
    if !angle.is_finite() {
        return 0.0;
    }
    let wrapped = angle.rem_euclid(TAU);
    if wrapped > PI { wrapped - TAU } else { wrapped }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_twist_only_counts_the_axis_and_wraps_at_pi() {
        let q = DQuat::from_rotation_z(0.75) * DQuat::from_rotation_x(0.4);
        assert!((signed_twist(q, DVec3::Z) - 0.75).abs() < 1e-9);
        // Reading the same pose about X is the swing, not the twist.
        assert!(signed_twist(q, DVec3::X).abs() <= PI);

        let long = DQuat::from_rotation_z(3.5);
        let wrapped = signed_twist(long, DVec3::Z);
        assert!((wrapped - (3.5 - TAU)).abs() < 1e-9, "{wrapped}");
        assert!((-PI..=PI).contains(&wrapped));

        let negative = signed_twist(DQuat::from_rotation_z(-2.5), DVec3::Z);
        assert!((negative + 2.5).abs() < 1e-9);
    }

    #[test]
    fn motor_validation_rejects_non_finite_and_negative_values() {
        let id = ConstraintId(1);
        assert!(HingeMotor::new(id, 0.3).is_valid());
        assert!(!HingeMotor::new(id, f64::NAN).is_valid());
        assert!(!HingeMotor::new(id, 0.3).with_stiffness(f64::NAN).is_valid());
        assert!(!HingeMotor::new(id, 0.3).with_stiffness(-1.0).is_valid());
        assert!(
            !HingeMotor::new(id, 0.3)
                .with_damping(f64::INFINITY)
                .is_valid()
        );
        assert!(!HingeMotor::new(id, 0.3).with_damping(-1.0).is_valid());
        assert!(!HingeMotor::new(id, 0.3).with_max_torque(0.0).is_valid());
        assert!(
            !HingeMotor::new(id, 0.3)
                .with_max_torque(f64::NAN)
                .is_valid()
        );
        // A pure damper is still usable; a zero cap is not.
        assert!(HingeMotor::new(id, 0.3).with_stiffness(0.0).is_valid());
    }

    #[test]
    fn motor_torque_scales_by_inertia_and_clamps() {
        let motor = HingeMotor::new(ConstraintId(1), 0.4);
        // command = 1600 * 0.4 = 640 1/s², I_eff = 0.125 kg·m².
        let torque = motor.torque(0.125, 0.0, 0.0);
        assert!((torque - 80.0).abs() < 1e-12, "{torque}");

        // Reversing the target reverses the sign.
        assert!((motor.with_target_angle(-0.4).torque(0.125, 0.0, 0.0) + 80.0).abs() < 1e-12);

        // Damping opposes a positive relative speed.
        assert!(motor.torque(0.125, 0.4, 1.0) < 0.0);

        // The cap is applied on the torque, not on the command.
        let capped = motor.with_max_torque(0.75).torque(0.125, 0.0, 0.0);
        assert!((capped - 0.75).abs() < 1e-15, "{capped}");
        assert!((motor.with_max_torque(0.75).torque(0.125, 0.0, 20.0) + 0.75).abs() < 1e-15);

        // Invalid inputs and a static pair are no-ops.
        assert_eq!(motor.torque(0.0, 0.0, 0.0), 0.0);
        assert_eq!(motor.torque(f64::NAN, 0.0, 0.0), 0.0);
        assert_eq!(motor.torque(0.125, f64::NAN, 0.0), 0.0);
        assert_eq!(motor.torque(0.125, 0.0, f64::INFINITY), 0.0);
        assert_eq!(motor.with_max_torque(f64::NAN).torque(0.125, 0.0, 0.0), 0.0);
    }

    #[test]
    fn default_cap_does_not_clamp_a_two_tonne_arm() {
        // Hinge rig of the testkit: 18 t base and 2 t arm, harmonic inertia
        // 1 / (1/19 000 + 1/2 000) = 1 809.52 kg·m², target 0.5 rad.
        let effective_inertia = 1.0 / (1.0 / 19_000.0 + 1.0 / 2_000.0);
        let demand = effective_inertia * crate::SIMULATED_SWIVEL_STIFFNESS * 0.5;
        assert!(
            demand > 1.0e6,
            "the old 1 MN·m cap would have clipped this {demand} N·m demand"
        );
        assert!(demand < DEFAULT_MOTOR_MAX_TORQUE);
        assert_eq!(DEFAULT_MOTOR_MAX_TORQUE, 1.0e7);

        let motor = HingeMotor::new(ConstraintId(1), 0.5);
        let torque = motor.torque(effective_inertia, 0.0, 0.0);
        assert!(
            (torque - demand).abs() < 1e-9,
            "expected the unsaturated {demand} N·m, got {torque}"
        );

        // An explicitly low cap still clamps: saturation is opt-in.
        let explicit = motor
            .with_max_torque(1.0e6)
            .torque(effective_inertia, 0.0, 0.0);
        assert_eq!(explicit, 1.0e6);
    }

    #[test]
    fn motor_json_round_trips_and_fills_defaults() {
        let motor = HingeMotor::new(ConstraintId(9), 0.25);
        let encoded = serde_json::to_string(&motor).expect("motor json");
        let decoded: HingeMotor = serde_json::from_str(&encoded).expect("motor decode");
        assert_eq!(motor, decoded);
        assert!(encoded.contains("target_angle"));

        let partial: HingeMotor =
            serde_json::from_str(r#"{"constraint": 9, "target_angle": 0.25}"#).expect("defaults");
        assert_eq!(partial, motor);
        assert_eq!(partial.stiffness, crate::SIMULATED_SWIVEL_STIFFNESS);
        assert_eq!(partial.damping, crate::SIMULATED_SWIVEL_DAMPING);
        assert_eq!(partial.max_torque, DEFAULT_MOTOR_MAX_TORQUE);
    }
}
