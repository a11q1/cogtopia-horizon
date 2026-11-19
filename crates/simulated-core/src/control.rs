//! Driver inputs, clamped before they reach any force computation.

use serde::{Deserialize, Serialize};

/// One control frame, all axes in `-1..=1` except throttle and brake in `0..=1`.
///
/// The struct is plain data: no key bindings, no networking, no HUD. The mod
/// layer fills it from a driver, the network deserialises it, and the vehicle
/// core only ever calls [`ControlState::sanitized`] first.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ControlState {
    /// Forward thrust, `0..=1`.
    pub throttle: f64,
    /// Steering, `-1` left to `1` right.
    pub steer: f64,
    /// Pitch, `-1` nose down to `1` nose up.
    pub pitch: f64,
    /// Roll, `-1` left to `1` right.
    pub roll: f64,
    /// Yaw, `-1` left to `1` right.
    pub yaw: f64,
    /// Braking force, `0..=1`.
    pub brake: f64,
}

impl ControlState {
    /// Neutral controls.
    pub fn neutral() -> Self {
        Self::default()
    }

    /// Full throttle, everything else neutral.
    pub fn forward() -> Self {
        Self {
            throttle: 1.0,
            ..Self::default()
        }
    }

    /// Clamp every field to its legal range and replace NaN/infinity with 0.
    ///
    /// Clamping is total: a driver, a corrupted packet or a mis-scaled joystick
    /// can never produce an unbounded force.
    pub fn sanitized(&self) -> Self {
        Self {
            throttle: clamp_unit(self.throttle),
            steer: clamp_signed(self.steer),
            pitch: clamp_signed(self.pitch),
            roll: clamp_signed(self.roll),
            yaw: clamp_signed(self.yaw),
            brake: clamp_unit(self.brake),
        }
    }

    /// True when every field is finite. Sanitising is still required for range.
    pub fn is_finite(&self) -> bool {
        self.throttle.is_finite()
            && self.steer.is_finite()
            && self.pitch.is_finite()
            && self.roll.is_finite()
            && self.yaw.is_finite()
            && self.brake.is_finite()
    }

    /// True when the sanitised state has no effect.
    pub fn is_neutral(&self) -> bool {
        *self == Self::neutral()
    }

    /// Combine two frames by addition, then sanitise. Used by a driver seat and
    /// a passenger seat fighting over the same contraption.
    pub fn combined(self, other: Self) -> Self {
        Self {
            throttle: self.throttle + other.throttle,
            steer: self.steer + other.steer,
            pitch: self.pitch + other.pitch,
            roll: self.roll + other.roll,
            yaw: self.yaw + other.yaw,
            brake: self.brake + other.brake,
        }
        .sanitized()
    }
}

/// Clamp to `0..=1`, mapping NaN and infinities to 0.
pub fn clamp_unit(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Clamp to `-1..=1`, mapping NaN and infinities to 0.
pub fn clamp_signed(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_is_all_zero() {
        let state = ControlState::neutral();
        assert!(state.is_neutral());
        assert!(state.is_finite());
        assert_eq!(state.sanitized(), state);
    }

    #[test]
    fn forward_sets_only_throttle() {
        let state = ControlState::forward();
        assert_eq!(state.throttle, 1.0);
        assert_eq!(state.steer, 0.0);
        assert_eq!(state.brake, 0.0);
    }

    #[test]
    fn combining_two_frames_saturates() {
        let a = ControlState {
            throttle: 0.8,
            steer: 0.7,
            ..ControlState::neutral()
        };
        let b = ControlState {
            throttle: 0.8,
            steer: -0.2,
            ..ControlState::neutral()
        };
        let sum = a.combined(b);
        assert_eq!(sum.throttle, 1.0);
        assert!((sum.steer - 0.5).abs() < 1e-12);
    }
}
