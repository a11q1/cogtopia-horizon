//! Pure kinetic-network model: no SDK types, so it can be solved and tested
//! without a host.
//!
//! The slice models one network per motor: a motor seeds the shafts on its six
//! faces, then each shaft continues only along its own `axis` (a vanilla log
//! state), so a network is a straight line or a fan of lines that meet at the
//! motor. Cogs, gearboxes and belts are later phases.
//!
//! The rules are deliberately small and explicit:
//!
//! - at most [`MAX_NETWORK_SHAFTS`] shafts join one motor;
//! - each shaft costs [`STRESS_PER_SHAFT`] SU;
//! - the motor supplies `rpm * CAPACITY_PER_RPM` SU;
//! - a network whose usage exceeds its capacity is overstressed and delivers
//!   `0` RPM, as Create stops an overstressed network instead of running it
//!   slowly.

use std::collections::{BTreeMap, VecDeque};

/// Hard bound on one motor's network, keeping a malformed world from turning a
/// tick into an unbounded walk.
pub const MAX_NETWORK_SHAFTS: usize = 4096;
/// Highest magnitude `setrpm` accepts, Create's creative motor limit.
pub const MAX_RPM: i32 = 256;
/// Stress used by one shaft.
pub const STRESS_PER_SHAFT: u32 = 8;
/// Stress supplied per RPM by the creative motor.
pub const CAPACITY_PER_RPM: u32 = 64;

/// A shaft's orientation, matching the vanilla `axis` property values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    /// Parse a vanilla `axis` value. Anything else is not a shaft.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "x" => Some(Self::X),
            "y" => Some(Self::Y),
            "z" => Some(Self::Z),
            _ => None,
        }
    }

    /// The property value written back to NBT.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Z => "z",
        }
    }

    /// The two directions a shaft continues in.
    pub fn dirs(self) -> [[i32; 3]; 2] {
        match self {
            Self::X => [[-1, 0, 0], [1, 0, 0]],
            Self::Y => [[0, -1, 0], [0, 1, 0]],
            Self::Z => [[0, 0, -1], [0, 0, 1]],
        }
    }
}

/// Walk every face of `motor` and return the shafts reachable from it.
///
/// `axis_at` answers a shaft's orientation, or `None` for anything else. It is
/// called at most once per visited position, in a deterministic order, so a
/// caller may read the world through it. The returned map is position to
/// distance in shafts from the motor.
pub fn collect(
    motor: [i32; 3],
    mut axis_at: impl FnMut([i32; 3]) -> Option<Axis>,
) -> BTreeMap<[i32; 3], i32> {
    let mut seen: BTreeMap<[i32; 3], i32> = BTreeMap::new();
    let mut queue: VecDeque<([i32; 3], Axis, i32)> = VecDeque::new();

    for direction in FACES {
        if seen.len() >= MAX_NETWORK_SHAFTS {
            break;
        }
        let position = offset(motor, direction);
        let Some(axis) = axis_at(position) else {
            continue;
        };
        if seen.insert(position, 1).is_none() {
            queue.push_back((position, axis, 1));
        }
    }

    while let Some((position, axis, distance)) = queue.pop_front() {
        for direction in axis.dirs() {
            if seen.len() >= MAX_NETWORK_SHAFTS {
                return seen;
            }
            let next = offset(position, direction);
            if seen.contains_key(&next) {
                continue;
            }
            let Some(next_axis) = axis_at(next) else {
                continue;
            };
            // A shaft only transmits to a collinear shaft: a bend needs a cog
            // or a gearbox, which this slice does not have.
            if next_axis != axis {
                continue;
            }
            seen.insert(next, distance + 1);
            queue.push_back((next, axis, distance + 1));
        }
    }

    seen
}

/// The six faces of a motor, in a fixed order so BFS seeds are deterministic.
const FACES: [[i32; 3]; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];

fn offset([x, y, z]: [i32; 3], [dx, dy, dz]: [i32; 3]) -> [i32; 3] {
    [x + dx, y + dy, z + dz]
}

/// What a motor delivers to one network this tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Load {
    /// RPM actually reaching the shafts; `0` when the network is overstressed
    /// or the motor is stopped.
    pub rpm: i32,
    /// SU used by the shafts.
    pub usage: u32,
    /// SU supplied at the requested RPM.
    pub capacity: u32,
    /// Whether usage exceeds capacity.
    pub overstressed: bool,
}

impl Load {
    /// Compute the delivered load for `shafts` shafts at `rpm`. A negative RPM
    /// is refused by `setrpm`; here it is clamped to the accepted range.
    pub fn new(rpm: i32, shafts: usize) -> Self {
        let rpm = rpm.clamp(0, MAX_RPM);
        let usage = u32::try_from(shafts)
            .unwrap_or(u32::MAX)
            .saturating_mul(STRESS_PER_SHAFT);
        let capacity = u32::try_from(rpm)
            .unwrap_or(u32::MAX)
            .saturating_mul(CAPACITY_PER_RPM);
        // A stopped motor delivers nothing; it is idle, not overstressed,
        // even though its shafts would exceed a zero capacity.
        let overstressed = rpm > 0 && usage > capacity;
        let delivered = if overstressed || rpm == 0 { 0 } else { rpm };
        Self {
            rpm: delivered,
            usage,
            capacity,
            overstressed,
        }
    }

    /// The status string stored in NBT and printed by `/create info`.
    pub fn status(self) -> &'static str {
        if self.overstressed {
            "overstressed"
        } else if self.rpm == 0 {
            "idle"
        } else {
            "running"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn line(from: i32, to: i32, axis: Axis, y: i32) -> impl FnMut([i32; 3]) -> Option<Axis> {
        move |[x, at_y, z]| match axis {
            Axis::X if at_y == y && z == 0 && (from..=to).contains(&x) => Some(axis),
            Axis::Y if x == y && z == 0 && (from..=to).contains(&at_y) => Some(axis),
            Axis::Z if x == 0 && at_y == y && (from..=to).contains(&z) => Some(axis),
            _ => None,
        }
    }

    #[test]
    fn a_line_along_one_axis_is_fully_reached() {
        let network = collect([0, 0, 0], line(1, 4, Axis::X, 0));
        assert_eq!(network.len(), 4);
        assert_eq!(network[&[1, 0, 0]], 1);
        assert_eq!(network[&[4, 0, 0]], 4);
    }

    #[test]
    fn a_perpendicular_shaft_stops_the_line() {
        // (2,0,0) is a Y shaft on the X line: the walk does not transmit
        // through it, and it is not adjacent to the motor either.
        let network = collect([0, 0, 0], |[x, y, z]| {
            if y == 0 && z == 0 && x == 1 {
                Some(Axis::X)
            } else if x == 2 && z == 0 && (0..=3).contains(&y) {
                Some(Axis::Y)
            } else {
                None
            }
        });
        assert!(network.contains_key(&[1, 0, 0]));
        assert!(!network.contains_key(&[2, 0, 0]));
        assert!(!network.contains_key(&[3, 0, 0]));
        assert!(!network.contains_key(&[2, 1, 0]));
    }

    #[test]
    fn each_face_of_the_motor_can_seed_a_line() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) | (2, 0, 0) => Some(Axis::X),
            (-1, 0, 0) => Some(Axis::X),
            (0, 1, 0) => Some(Axis::Y),
            (0, 0, 1) => Some(Axis::Z),
            _ => None,
        });
        assert_eq!(network.len(), 5);
    }

    #[test]
    fn the_network_cap_stops_the_walk() {
        let calls = Cell::new(0usize);
        let network = collect([0, 0, 0], |[x, y, z]| {
            calls.set(calls.get() + 1);
            (y == 0 && z == 0 && x > 0).then_some(Axis::X)
        });
        assert_eq!(network.len(), MAX_NETWORK_SHAFTS);
        assert!(calls.get() <= 2 * MAX_NETWORK_SHAFTS + 8);
    }

    #[test]
    fn stress_matches_the_documented_rule() {
        // 16 RPM: 1024 SU, so 128 shafts fit and 129 overstress.
        assert!(!Load::new(16, 128).overstressed);
        assert_eq!(Load::new(16, 128).usage, 1024);
        assert_eq!(Load::new(16, 128).capacity, 1024);
        assert!(Load::new(16, 129).overstressed);
        assert_eq!(Load::new(16, 129).rpm, 0);
        assert_eq!(Load::new(16, 129).status(), "overstressed");
    }

    #[test]
    fn a_stopped_motor_delivers_nothing() {
        let load = Load::new(0, 3);
        assert_eq!(load.rpm, 0);
        assert_eq!(load.status(), "idle");
        assert_eq!(load.capacity, 0);
    }

    #[test]
    fn rpm_is_clamped_to_the_accepted_range() {
        assert_eq!(Load::new(-8, 1).capacity, 0);
        assert_eq!(Load::new(9999, 1).capacity, 256 * CAPACITY_PER_RPM);
    }
}
