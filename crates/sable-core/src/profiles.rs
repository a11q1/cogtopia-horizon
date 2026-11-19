//! The two mass/gravity profiles used in Horizon.
//!
//! `sable-core` keeps its original **MC-like defaults** because the hovercraft
//! and rover scenarios were tuned against them:
//!
//! * [`DEFAULT_DENSITY`](crate::DEFAULT_DENSITY) = 1 000 kg/m³ (one tonne per
//!   full block, every material);
//! * the testkit contract gravity, `(0, -32, 0)` m/s², which is Minecraft's
//!   entity gravity, not Earth's.
//!
//! The **Sable 2.0.3 Java runtime profile** is different, and it is measured:
//! the Java oracle (`tests/java-oracles/sable_runtime.json`, CT 153, Sable
//! `2.0.3`, NeoForge 21.1.234) fit a single stone block's 25 one-tick samples
//! to `v' = v·(1 − d·dt) + g·dt` at 20 Hz and got
//!
//! * `g = 10.951 m/s²` (residual RMSE 8.7 × 10⁻⁵),
//! * `d = 0.08962 s⁻¹` for **both** linear and angular damping,
//! * terminal velocity `g / d = 122.19 m/s`.
//!
//! The same runtime measured the mass table: **stone 2.0 mass units per full
//! block**, oak planks 0.5, iron 4.0, wool and fences 0.25, stone slab 1.0,
//! bedrock 1000. `sable:mass` is an absolute mass per block, not a density, and
//! `sable:volume` (0.25 / 0.5 / 1.0) does not scale it — a stone slab weighs
//! 1.0, not 0.5.
//!
//! # A consistent game-unit scale (the absolute unit is not proven)
//!
//! The runtime only measured `J / Δv`, so it proves the *ratios* (stone =
//! 2.0 units, iron = 4.0, …), not the absolute unit. This module therefore
//! adopts a **numeric convention**: [`SABLE_MASS_UNIT_KG`] = 1.0, i.e. one
//! Sable mass unit is one kilogram *numerically*. That is not a claim that a
//! Sable mass unit is a physical kilogram; it is the choice that forces mass,
//! force, spring rate and impulse to share one unit system.
//!
//! Under this convention a full stone block weighs 2.0 units = 2.0 numerical
//! kilograms, i.e. [`SABLE_STONE_DENSITY_KG_M3`] = 2.0. The earlier
//! "1 unit = 1 tonne" hypothesis made the same block 2 000 kg; the measured
//! suspension `k = 400·ScrollValue N/m` then could not carry a 2 000 kg body
//! (4 × 4 000 N/m × 0.9687 m = 15.5 kN against a 21.9 kN weight), a symptom of
//! mixing a tonne-scale mass with a newton-scale spring. On the numeric scale
//! the same 7 × 7 × 1 platform weighs 98 kg and the four wheels support it with
//! about 0.067 m of static compression, inside their 0.9687 m travel.
//!
//! A different absolute unit would scale every mass, impulse and inertia by
//! the same factor without changing a trajectory or a compression ratio; the
//! physical unit still has to be pinned by a known thrust or a scale.
//!
//! # Which profile does what
//!
//! * `hovercraft`, `rover` and the frozen API keep the MC-like profile
//!   (32 m/s², 1 000 kg/m³). Nothing in this module changes them.
//! * `cogtopia-testkit::java_parity` uses the constants below to replay the
//!   oracle measurements on a real [`SableWorld`](crate::SableWorld).
//!
//! These are *engine measurements*, not tuning knobs: do not use them to make a
//! scenario pass.

/// Gravity measured in the Sable 2.0.3 Java runtime, in m/s².
///
/// The oracle fit 25 one-tick free-fall samples at 20 Hz:
/// `g = 10.951 m/s²`, residual RMSE 8.7 × 10⁻⁵. It is **not** Minecraft's
/// 32 m/s² and not Earth's 9.81: the ratio to the MC-like contract gravity is
/// 0.3422.
pub const SABLE_GRAVITY_M_S2: f64 = 10.951;

/// Linear damping measured in the Sable 2.0.3 Java runtime, in s⁻¹.
///
/// The oracle's discrete fit (`v' = v·(1 − d·dt) + g·dt`, `dt = 1/20 s`) gives
/// 0.08962 s⁻¹, i.e. 0.448 % per tick. Rapier's default is 0.
pub const SABLE_LINEAR_DAMPING_PER_S: f64 = 0.08962;

/// Angular damping measured in the Sable 2.0.3 Java runtime, in s⁻¹.
///
/// The oracle reports the same 0.08962 s⁻¹ for the angular velocity after an
/// angular impulse.
pub const SABLE_ANGULAR_DAMPING_PER_S: f64 = 0.08962;

/// Terminal velocity implied by [`SABLE_GRAVITY_M_S2`] and
/// [`SABLE_LINEAR_DAMPING_PER_S`], in m/s.
///
/// `g / d = 122.19 m/s`. The long-fall run only reached 101.57 m/s after
/// 17.35 s, still accelerating.
pub const SABLE_TERMINAL_VELOCITY_M_S: f64 = 122.19;

/// The Sable profile's numeric mass unit, in kg.
///
/// The runtime measures only `J / Δv`, so this is a unit convention, not a
/// measurement: one Sable mass unit is one kilogram **numerically**. It puts
/// mass, force (N), spring rate (N/m) and impulse (N·s) in the same system;
/// the absolute physical unit is unproven. See the module docs.
pub const SABLE_MASS_UNIT_KG: f64 = 1.0;

/// `sable:mass` of a full stone block, in Sable mass units.
///
/// Measured: `sable spawn platform 1 minecraft:stone` reports `Mass 18.0` for
/// 9 blocks, so 2.0 units per block.
pub const SABLE_STONE_MASS_PER_BLOCK: f64 = 2.0;

/// `sable:mass` of a full oak-planks block, in Sable mass units (measured 0.5).
pub const SABLE_OAK_PLANKS_MASS_PER_BLOCK: f64 = 0.5;

/// `sable:mass` of a full iron block, in Sable mass units (measured 4.0).
pub const SABLE_IRON_BLOCK_MASS_PER_BLOCK: f64 = 4.0;

/// `sable:mass` of a full white-wool block, in Sable mass units (measured 0.25).
pub const SABLE_WOOL_MASS_PER_BLOCK: f64 = 0.25;

/// `sable:mass` of a stone slab, in Sable mass units (measured 1.0).
///
/// A slab occupies half a block of `volume` but still weighs 1.0: `volume`
/// drives fluid displacement, never mass.
pub const SABLE_STONE_SLAB_MASS_PER_BLOCK: f64 = 1.0;

/// Density of a full stone block in the numeric game units, in kg/m³.
///
/// A full block is 1 m³ and weighs 2.0 mass units, so the numeric density is
/// `2.0 units × 1.0 kg / 1 m³ = 2.0 kg/m³`. This is the consistent game-unit
/// scale, not a claim about real stone: the absolute unit is unproven.
pub const SABLE_STONE_DENSITY_KG_M3: f64 = 2.0;

/// Converts Sable mass units to the profile's numeric kilograms.
///
/// This is [`SABLE_MASS_UNIT_KG`] multiplied by `units`; the absolute unit is
/// not proven by the runtime, only the ratios are.
pub fn mass_units_to_kg(units: f64) -> f64 {
    units * SABLE_MASS_UNIT_KG
}

/// Density in kg/m³ of a full 1 m³ block with `mass_per_block` Sable units.
///
/// `block_density_kg_m3(SABLE_STONE_MASS_PER_BLOCK)` is
/// [`SABLE_STONE_DENSITY_KG_M3`].
pub fn block_density_kg_m3(mass_per_block: f64) -> f64 {
    mass_units_to_kg(mass_per_block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stone_density_follows_from_the_mass_unit() {
        assert_eq!(
            block_density_kg_m3(SABLE_STONE_MASS_PER_BLOCK),
            SABLE_STONE_DENSITY_KG_M3
        );
        assert_eq!(SABLE_STONE_DENSITY_KG_M3, 2.0);
    }

    #[test]
    fn block_density_of_a_full_stone_block_is_two() {
        assert_eq!(block_density_kg_m3(2.0), 2.0);
        assert_eq!(mass_units_to_kg(SABLE_STONE_MASS_PER_BLOCK), 2.0);
    }

    #[test]
    fn terminal_velocity_is_g_over_d() {
        let implied = SABLE_GRAVITY_M_S2 / SABLE_LINEAR_DAMPING_PER_S;
        assert!(
            (implied - SABLE_TERMINAL_VELOCITY_M_S).abs() < 0.01,
            "g/d = {implied} vs {}",
            SABLE_TERMINAL_VELOCITY_M_S
        );
    }
}
