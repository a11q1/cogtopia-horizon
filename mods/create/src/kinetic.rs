//! Pure kinetic-network model: no SDK types, so it can be solved and tested
//! without a host.
//!
//! The slice models one network per motor as a small graph:
//!
//! - a motor seeds every node on its six faces;
//! - a shaft or a cog continues along its own `axis`;
//! - two cogs with the same axis mesh when they are side by side across that
//!   axis, and the driven one turns at `size_driver / size_driven` times the
//!   driver's speed (a large cog driving a small one doubles it);
//! - a gearbox couples any two of its six faces at 1:1, which is the only way
//!   to turn a network through 90° here;
//! - a press, a mixer and an encased fan are leaves: they take rotation but do
//!   not transmit it.
//!
//! Stress and the network cap stay the small explicit rules of the first
//! slice: [`MAX_NETWORK_NODES`] nodes, [`STRESS_PER_SHAFT`] SU for a shaft,
//! 8 SU for a small cog, 16 for a large one, a press, a mixer, a fan or a saw,
//! 8 for a gearbox, and `rpm * CAPACITY_PER_RPM` SU supplied by the motor.

use std::collections::{BTreeMap, VecDeque};

/// Hard bound on one motor's network, keeping a malformed world from turning a
/// tick into an unbounded walk.
pub const MAX_NETWORK_NODES: usize = 4096;
/// Highest magnitude `setrpm` accepts, Create's creative motor limit.
pub const MAX_RPM: i32 = 256;
/// Stress used by one shaft, one small cog or one gearbox.
pub const STRESS_PER_SHAFT: u32 = 8;
/// Stress used by one large cog.
pub const STRESS_LARGE_COG: u32 = 16;
/// Stress supplied per RPM by the creative motor.
pub const CAPACITY_PER_RPM: u32 = 64;
/// Largest ratio numerator or denominator a network may accumulate. A chain of
/// 2:1 meshes stops growing here instead of overflowing.
pub const MAX_RATIO_TERM: u32 = 4096;

/// A rotation axis, matching the vanilla `axis` property values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    /// Parse a vanilla `axis` value.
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

    /// The two directions a shaft or cog continues in.
    pub fn dirs(self) -> [[i32; 3]; 2] {
        match self {
            Self::X => [[-1, 0, 0], [1, 0, 0]],
            Self::Y => [[0, -1, 0], [0, 1, 0]],
            Self::Z => [[0, 0, -1], [0, 0, 1]],
        }
    }

    /// The four directions across the axis, where two cogs mesh.
    pub fn radial(self) -> [[i32; 3]; 4] {
        match self {
            Self::X => [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1]],
            Self::Y => [[-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]],
            Self::Z => [[-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0]],
        }
    }
}

/// What one block contributes to a network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Shaft,
    /// A clutch: transmits like a shaft while it is not powered.
    Clutch,
    /// A gearshift: transmits like a shaft, reversing when powered.
    Gearshift,
    /// A cogwheel; `size` is 1 for the small one and 2 for the large one.
    Cog {
        size: u32,
    },
    /// A gearbox couples any two faces at 1:1.
    Gearbox,
    /// A press is a leaf: it takes rotation but does not transmit it.
    Press,
    /// A mixer is a leaf, like a press.
    Mixer,
    /// An encased fan is a leaf, like a press.
    Fan,
    /// A saw is a leaf, like a press.
    Saw,
}

impl Kind {
    /// Stress this node uses.
    pub fn weight(self) -> u32 {
        match self {
            Self::Shaft | Self::Clutch | Self::Gearshift | Self::Gearbox => STRESS_PER_SHAFT,
            Self::Press | Self::Mixer | Self::Fan | Self::Saw => STRESS_LARGE_COG,
            Self::Cog { size: 1 } => STRESS_PER_SHAFT,
            Self::Cog { .. } => STRESS_LARGE_COG,
        }
    }

    /// Whether two cogs mesh side by side: both are cogs with the same axis.
    fn meshes_with(self, other: Self) -> bool {
        matches!((self, other), (Self::Cog { .. }, Self::Cog { .. }))
    }

    fn cog_size(self) -> Option<u32> {
        match self {
            Self::Cog { size } => Some(size),
            _ => None,
        }
    }
}

/// One node as the solver sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    /// `None` only for a gearbox, which has no rotation axis of its own.
    pub axis: Option<Axis>,
    /// A gearshift reverses the network when this is true; other nodes ignore it.
    pub reversed: bool,
}

impl Node {
    pub fn shaft(axis: Axis) -> Self {
        Self {
            kind: Kind::Shaft,
            axis: Some(axis),
            reversed: false,
        }
    }

    pub fn clutch(axis: Axis) -> Self {
        Self {
            kind: Kind::Clutch,
            axis: Some(axis),
            reversed: false,
        }
    }

    pub fn cog(axis: Axis, size: u32) -> Self {
        Self {
            kind: Kind::Cog { size },
            axis: Some(axis),
            reversed: false,
        }
    }

    pub fn gearshift(axis: Axis, reversed: bool) -> Self {
        Self {
            kind: Kind::Gearshift,
            axis: Some(axis),
            reversed,
        }
    }

    pub fn gearbox() -> Self {
        Self {
            kind: Kind::Gearbox,
            axis: None,
            reversed: false,
        }
    }

    pub fn press() -> Self {
        Self {
            kind: Kind::Press,
            axis: None,
            reversed: false,
        }
    }

    pub fn mixer() -> Self {
        Self {
            kind: Kind::Mixer,
            axis: None,
            reversed: false,
        }
    }

    pub fn fan() -> Self {
        Self {
            kind: Kind::Fan,
            axis: None,
            reversed: false,
        }
    }

    pub fn saw() -> Self {
        Self {
            kind: Kind::Saw,
            axis: None,
            reversed: false,
        }
    }
}

/// An exact speed ratio, reduced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ratio {
    pub num: u32,
    pub den: u32,
}

impl Ratio {
    pub const ONE: Self = Self { num: 1, den: 1 };

    /// Multiply by `num / den`, reducing and refusing a term above
    /// [`MAX_RATIO_TERM`].
    pub fn multiply(self, num: u32, den: u32) -> Option<Self> {
        if num == 0 || den == 0 {
            return None;
        }
        let num = self.num.checked_mul(num)?;
        let den = self.den.checked_mul(den)?;
        let gcd = gcd(num, den);
        let num = num / gcd;
        let den = den / gcd;
        (num <= MAX_RATIO_TERM && den <= MAX_RATIO_TERM).then_some(Self { num, den })
    }

    /// The RPM this ratio delivers from `base`.
    pub fn rpm(self, base: i32) -> i32 {
        let value = base as i64 * self.num as i64 / self.den as i64;
        value.clamp(-(MAX_RPM as i64), MAX_RPM as i64) as i32
    }
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let next = a % b;
        a = b;
        b = next;
    }
    a.max(1)
}

/// What the walk learned about one reached node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    pub distance: i32,
    pub ratio: Ratio,
    /// `1` for the motor's direction, `-1` after a cog mesh or a powered
    /// gearshift.
    pub direction: i8,
}

/// Walk every face of `motor` and return the nodes reachable from it.
///
/// `node_at` answers the node at a position, or `None` for anything that is not
/// part of a network. It is called in a deterministic order, at most once per
/// visited position, so a caller may read the world through it.
pub fn collect(
    motor: [i32; 3],
    mut node_at: impl FnMut([i32; 3]) -> Option<Node>,
) -> BTreeMap<[i32; 3], Reach> {
    let mut reached: BTreeMap<[i32; 3], Reach> = BTreeMap::new();
    let mut queue: VecDeque<([i32; 3], Node, Reach)> = VecDeque::new();

    for direction in FACES {
        if reached.len() >= MAX_NETWORK_NODES {
            break;
        }
        let position = offset(motor, direction);
        let Some(node) = node_at(position) else {
            continue;
        };
        let reach = Reach {
            distance: 1,
            ratio: Ratio::ONE,
            direction: 1,
        };
        if reached.insert(position, reach).is_none() {
            queue.push_back((position, node, reach));
        }
    }

    while let Some((position, node, reach)) = queue.pop_front() {
        for (next, edge) in edges(position, node) {
            if reached.len() >= MAX_NETWORK_NODES {
                return reached;
            }
            if reached.contains_key(&next) {
                continue;
            }
            let Some(neighbour) = node_at(next) else {
                continue;
            };
            let Some(ratio) = edge.ratio(reach.ratio, node, neighbour) else {
                continue;
            };
            // A gearshift reverses everything downstream of it; a cog mesh
            // reverses the driven cog.
            let outgoing = if node.reversed {
                -reach.direction
            } else {
                reach.direction
            };
            let direction = if edge == Edge::Radial {
                -outgoing
            } else {
                outgoing
            };
            let reach = Reach {
                distance: reach.distance + 1,
                ratio,
                direction,
            };
            reached.insert(next, reach);
            queue.push_back((next, neighbour, reach));
        }
    }

    reached
}

/// How two adjacent nodes may couple.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    /// Along a shaft or cog's axis: a shaft, a cog on the same axis, or a
    /// gearbox.
    Axial,
    /// Across a cog's axis: another cog with the same axis, at a size ratio.
    Radial,
    /// Any face of a gearbox, at 1:1.
    Any,
}

impl Edge {
    fn ratio(self, ratio: Ratio, from: Node, to: Node) -> Option<Ratio> {
        match self {
            Self::Any => Some(ratio),
            Self::Axial => match (from.axis, to.axis, to.kind) {
                (_, _, Kind::Gearbox | Kind::Press | Kind::Mixer | Kind::Fan | Kind::Saw) => {
                    Some(ratio)
                }
                (Some(a), Some(b), _) if a == b => Some(ratio),
                _ => None,
            },
            Self::Radial => mesh_ratio(ratio, from, to),
        }
    }
}

/// The adjacent positions a node offers, with the edge kind.
fn edges(position: [i32; 3], node: Node) -> Vec<([i32; 3], Edge)> {
    let mut out = Vec::new();
    match node.kind {
        Kind::Gearbox => {
            for direction in FACES {
                out.push((offset(position, direction), Edge::Any));
            }
        }
        Kind::Press | Kind::Mixer | Kind::Fan | Kind::Saw => {}
        Kind::Shaft | Kind::Clutch | Kind::Gearshift | Kind::Cog { .. } => {
            let Some(axis) = node.axis else {
                return out;
            };
            for direction in axis.dirs() {
                out.push((offset(position, direction), Edge::Axial));
            }
            if node.kind.cog_size().is_some() {
                for direction in axis.radial() {
                    out.push((offset(position, direction), Edge::Radial));
                }
            }
        }
    }
    out
}

/// The ratio after a cog mesh from `driver` to `driven`, or `None` when they do
/// not mesh.
pub fn mesh_ratio(ratio: Ratio, driver: Node, driven: Node) -> Option<Ratio> {
    if !driver.kind.meshes_with(driven.kind) {
        return None;
    }
    if driver.axis != driven.axis || driver.axis.is_none() {
        return None;
    }
    let from = driver.kind.cog_size()?;
    let to = driven.kind.cog_size()?;
    ratio.multiply(from, to)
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
    /// RPM at the motor; each node applies its own [`Ratio`].
    pub rpm: i32,
    /// SU used by the network.
    pub usage: u32,
    /// SU supplied at the requested RPM.
    pub capacity: u32,
    /// Whether usage exceeds capacity.
    pub overstressed: bool,
}

impl Load {
    /// Compute the delivered load for `usage` SU at `rpm`.
    pub fn new(rpm: i32, usage: u32) -> Self {
        let rpm = rpm.clamp(-MAX_RPM, MAX_RPM);
        let magnitude = rpm.unsigned_abs();
        let capacity = magnitude.saturating_mul(CAPACITY_PER_RPM);
        // A stopped motor delivers nothing; it is idle, not overstressed,
        // even though its network would exceed a zero capacity.
        let overstressed = magnitude > 0 && usage > capacity;
        let delivered = if overstressed { 0 } else { rpm };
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

    fn axis_x(from: i32, to: i32, y: i32, z: i32) -> impl FnMut([i32; 3]) -> Option<Node> {
        move |[x, at_y, at_z]| {
            ((from..=to).contains(&x) && at_y == y && at_z == z).then_some(Node::shaft(Axis::X))
        }
    }

    #[test]
    fn a_gearshift_reverses_the_network_when_powered() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::gearshift(Axis::X, true)),
            (2, 0, 0) => Some(Node::shaft(Axis::X)),
            _ => None,
        });
        assert_eq!(network[&[1, 0, 0]].direction, 1);
        assert_eq!(network[&[2, 0, 0]].direction, -1);
    }

    #[test]
    fn a_cog_mesh_reverses_the_driven_cog() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::cog(Axis::X, 1)),
            (1, 0, 1) => Some(Node::cog(Axis::X, 2)),
            _ => None,
        });
        assert_eq!(network[&[1, 0, 0]].direction, 1);
        assert_eq!(network[&[1, 0, 1]].direction, -1);
        // The ratio alone halves the magnitude; the mesh's direction flips
        // the sign, which `Reach::direction` carries.
        assert_eq!(network[&[1, 0, 1]].ratio.rpm(-16), -8);
    }

    #[test]
    fn a_press_is_a_leaf_that_takes_rotation() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::shaft(Axis::X)),
            (2, 0, 0) => Some(Node::press()),
            (3, 0, 0) => Some(Node::shaft(Axis::X)),
            _ => None,
        });
        assert!(network.contains_key(&[2, 0, 0]));
        assert!(!network.contains_key(&[3, 0, 0]));
    }

    #[test]
    fn a_mixer_is_a_leaf_too() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::mixer()),
            (2, 0, 0) => Some(Node::shaft(Axis::X)),
            _ => None,
        });
        assert!(network.contains_key(&[1, 0, 0]));
        assert!(!network.contains_key(&[2, 0, 0]));
    }

    #[test]
    fn a_saw_is_a_leaf_that_takes_rotation() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::shaft(Axis::X)),
            (2, 0, 0) => Some(Node::saw()),
            (3, 0, 0) => Some(Node::shaft(Axis::X)),
            _ => None,
        });
        assert!(network.contains_key(&[2, 0, 0]));
        assert!(!network.contains_key(&[3, 0, 0]));
    }

    #[test]
    fn a_saw_is_reached_from_an_adjacent_gearbox() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::gearbox()),
            (1, 1, 0) => Some(Node::saw()),
            _ => None,
        });
        assert_eq!(network[&[1, 1, 0]].ratio, Ratio::ONE);
        assert_eq!(network[&[1, 1, 0]].distance, 2);
    }

    #[test]
    fn a_saw_is_reached_along_a_cog_axis() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::cog(Axis::X, 1)),
            (2, 0, 0) => Some(Node::saw()),
            _ => None,
        });
        assert_eq!(network[&[2, 0, 0]].distance, 2);
        assert_eq!(network[&[2, 0, 0]].ratio, Ratio::ONE);
    }

    #[test]
    fn a_fan_is_a_leaf_like_a_press() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::shaft(Axis::X)),
            (2, 0, 0) => Some(Node::fan()),
            (3, 0, 0) => Some(Node::shaft(Axis::X)),
            _ => None,
        });
        assert!(network.contains_key(&[2, 0, 0]));
        assert!(!network.contains_key(&[3, 0, 0]));
        assert_eq!(Node::fan().kind.weight(), STRESS_LARGE_COG);
    }

    #[test]
    fn a_clutch_transmits_like_a_shaft() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::clutch(Axis::X)),
            (2, 0, 0) => Some(Node::shaft(Axis::X)),
            _ => None,
        });
        assert_eq!(network[&[1, 0, 0]].ratio, Ratio::ONE);
        assert_eq!(network[&[2, 0, 0]].distance, 2);
    }

    #[test]
    fn a_line_along_one_axis_is_fully_reached() {
        let network = collect([0, 0, 0], axis_x(1, 4, 0, 0));
        assert_eq!(network.len(), 4);
        assert_eq!(network[&[1, 0, 0]].distance, 1);
        assert_eq!(network[&[4, 0, 0]].distance, 4);
        assert_eq!(network[&[4, 0, 0]].ratio, Ratio::ONE);
    }

    #[test]
    fn a_perpendicular_shaft_stops_the_line() {
        let network = collect([0, 0, 0], |[x, y, z]| {
            if y == 0 && z == 0 && x == 1 {
                Some(Node::shaft(Axis::X))
            } else if x == 1 && z == 0 && y == 1 {
                Some(Node::shaft(Axis::Y))
            } else {
                None
            }
        });
        assert!(network.contains_key(&[1, 0, 0]));
        assert!(!network.contains_key(&[1, 1, 0]));
    }

    #[test]
    fn a_gearbox_turns_the_network_through_a_right_angle() {
        let network = collect([0, 0, 0], |[x, y, z]| {
            if y == 0 && z == 0 && x == 1 {
                Some(Node::shaft(Axis::X))
            } else if y == 0 && z == 0 && x == 2 {
                Some(Node::gearbox())
            } else if x == 2 && z == 1 && y == 0 {
                Some(Node::shaft(Axis::Z))
            } else {
                None
            }
        });
        assert_eq!(network[&[2, 0, 0]].ratio, Ratio::ONE);
        assert_eq!(network[&[2, 0, 1]].ratio, Ratio::ONE);
        assert_eq!(network[&[2, 0, 1]].distance, 3);
    }

    #[test]
    fn a_small_cog_driving_a_large_one_halves_the_speed() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::cog(Axis::X, 1)),
            (1, 0, 1) => Some(Node::cog(Axis::X, 2)),
            _ => None,
        });
        assert_eq!(network[&[1, 0, 1]].ratio, Ratio { num: 1, den: 2 });
        assert_eq!(network[&[1, 0, 1]].ratio.rpm(16), 8);
    }

    #[test]
    fn a_large_cog_driving_a_small_one_doubles_the_speed() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::cog(Axis::X, 2)),
            (1, 0, 1) => Some(Node::cog(Axis::X, 1)),
            _ => None,
        });
        assert_eq!(network[&[1, 0, 1]].ratio, Ratio { num: 2, den: 1 });
        assert_eq!(network[&[1, 0, 1]].ratio.rpm(16), 32);
    }

    #[test]
    fn cogs_with_different_axes_do_not_mesh() {
        let network = collect([0, 0, 0], |[x, y, z]| match (x, y, z) {
            (1, 0, 0) => Some(Node::cog(Axis::X, 1)),
            (1, 0, 1) => Some(Node::cog(Axis::Y, 1)),
            _ => None,
        });
        assert!(!network.contains_key(&[1, 0, 1]));
    }

    #[test]
    fn the_network_cap_stops_the_walk() {
        let calls = Cell::new(0usize);
        let network = collect([0, 0, 0], |[x, y, z]| {
            calls.set(calls.get() + 1);
            (y == 0 && z == 0 && x > 0).then_some(Node::shaft(Axis::X))
        });
        assert_eq!(network.len(), MAX_NETWORK_NODES);
        assert!(calls.get() <= 6 * MAX_NETWORK_NODES);
    }

    #[test]
    fn stress_matches_the_documented_rule() {
        // 16 RPM: 1024 SU. A line of 128 shafts fits; 129 does not.
        let fits = Load::new(16, 128 * STRESS_PER_SHAFT);
        assert!(!fits.overstressed);
        assert_eq!(fits.usage, 1024);
        assert_eq!(fits.capacity, 1024);

        let over = Load::new(16, 129 * STRESS_PER_SHAFT);
        assert!(over.overstressed);
        assert_eq!(over.rpm, 0);
        assert_eq!(over.status(), "overstressed");
    }

    #[test]
    fn a_stopped_motor_delivers_nothing() {
        let load = Load::new(0, 3 * STRESS_PER_SHAFT);
        assert_eq!(load.rpm, 0);
        assert_eq!(load.status(), "idle");
        assert_eq!(load.capacity, 0);
    }

    #[test]
    fn rpm_is_clamped_to_the_accepted_range() {
        assert_eq!(Load::new(-8, 1).capacity, 8 * CAPACITY_PER_RPM);
        assert_eq!(Load::new(9999, 1).capacity, 256 * CAPACITY_PER_RPM);
    }

    #[test]
    fn a_ratio_stops_growing_past_its_term_cap() {
        let mut ratio = Ratio::ONE;
        for _ in 0..12 {
            ratio = ratio.multiply(2, 1).expect("still inside the cap");
        }
        assert_eq!(
            ratio,
            Ratio {
                num: MAX_RATIO_TERM,
                den: 1
            }
        );
        assert!(ratio.multiply(2, 1).is_none());
    }
}
