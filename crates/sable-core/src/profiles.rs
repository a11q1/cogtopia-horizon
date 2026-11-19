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
//! # The absolute mass unit is not proven
//!
//! The runtime only measured `J / Δv`, so it proves the *ratios* (stone =
//! 2.0 units, iron = 4.0, …), not the absolute unit. The oracle adopts the
//! coherent hypothesis **1 mass unit = 1 tonne = 1 000 kg** (stone then has
//! 2 000 kg/m³, a plausible density), and so does this module. That hypothesis
//! is what turns `mass 2.0` into [`SABLE_STONE_DENSITY_KG_M3`]; a different
//! absolute unit would scale every mass, impulse and inertia by the same
//! factor without changing any trajectory.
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

/// The oracle's working hypothesis for the absolute mass unit, in kg.
///
/// The runtime measures only `J / Δv`, so this is an assumption, not a
/// measurement: **1 Sable mass unit = 1 tonne**. See the module docs.
pub const SABLE_MASS_UNIT_KG: f64 = 1000.0;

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

/// Density of stone under the 1 unit = 1 tonne hypothesis, in kg/m³.
///
/// A full block is 1 m³, so `2.0 units × 1 000 kg / 1 m³ = 2 000 kg/m³`.
pub const SABLE_STONE_DENSITY_KG_M3: f64 = 2_000.0;

/// Converts Sable mass units to kilograms under the oracle's hypothesis.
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
        assert_eq!(SABLE_STONE_DENSITY_KG_M3, 2_000.0);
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
