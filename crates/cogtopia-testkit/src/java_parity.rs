//! `java_parity` scenario: replay the Sable 2.0.3 Java oracle measurements.
//!
//! # Oracle
//!
//! The Java oracle (`tests/java-oracles/sable_runtime.json`, CT 153, Sable
//! `2.0.3`, NeoForge 21.1.234, MC 1.21.1) measured a real server over RCON, not
//! a synthetic model. The numbers replayed here are the ones that change the
//! port:
//!
//! | Quantity | Java | `sable-core` default |
//! | --- | ---: | ---: |
//! | gravity | **10.951 m/s²** | 32 m/s² (contract) |
//! | linear/angular damping | **0.08962 s⁻¹** | 0 |
//! | stone mass | **2.0 units / block** | 1 000 kg / block |
//! | terminal velocity | 122.19 m/s | — |
//!
//! The mass unit is a **numeric game-unit convention**, [`SABLE_MASS_UNIT_KG`]
//! = 1.0; the runtime proves only `J/Δv`, so the absolute physical unit is
//! assumed, never measured. With one mass unit = one numerical kilogram, a
//! full stone block is 2.0 and a 7 × 7 × 1 platform is 98.0. All constants come
//! from [`sable_core::profiles`], not from this module.
//!
//! # What is compared
//!
//! 1. [`free_fall`] — one stone block from y = 3000 m, 25 one-tick Java samples
//!    at ticks 1, 3, …, 49 (0.05 s apart). Our world steps at 1/60 s, so a Java
//!    tick is 3 steps. Velocity is compared to 1 % of the Java value and
//!    position to the mission's 5 mm. The trajectory is mass-independent, so
//!    the scale change only moves the reported absolute mass.
//! 2. [`linear_impulse`] — 7 × 7 × 1 stone platform, 98.0 kg, a 98.0 N·s
//!    impulse through the centre of mass on `+X`. The Java runtime measured
//!    Δv = 1.000 m/s; the contract tolerance is ±0.5 %.
//! 3. [`inertia_and_com`] — the same platform against the cube + Huygens model
//!    (`I = 408.334 / 800.335 / 408.335` kg·m², Java's numeric
//!    `408.333 / 800.333 / 408.333`), and the asymmetric 4-block geometry from
//!    the JSON against its measured COM `(21.75, −58.25, 20.5)`.
//! 4. [`rest_on_terrain`] — the 7 × 7 platform flush on a static ground whose
//!    top face is y = −59, sampled at Java tick 20 and 600. Java sank 2.51 mm
//!    and drifted 0.12 mm over 600 ticks.
//!
//! # The free-fall residual is real and is not hidden
//!
//! The shipped `SableWorld` is Rapier 0.36, whose staged solver runs
//! `num_solver_iterations` (default 4) substeps per step and applies damping
//! with Rapier's implicit factor `1/(1 + d·h)`. The Java runtime advances at
//! 20 Hz and its damping fit is the *explicit* recurrence
//! `v' = v·(1 − d·dt) + g·dt`.
//!
//! The scenario therefore runs the opt-in
//! [`IntegrationProfile`](sable_core::IntegrationProfile) `JAVA_INTEGRATION`:
//! Rapier damping is zeroed and [`JAVA_INTEGRATION`] applies the Java
//! recurrence once per 60 Hz tick, before the internal steps. That halves the
//! velocity residual (0.295 % → 0.147 %) and makes the impulse exactly `J/m`,
//! but it does **not** fix the position:
//!
//! * Java's position samples are not a symplectic trajectory. A constant
//!   position fraction `f` in `y += ((1−f)·v_prev + f·v_curr)·dt` best fits the
//!   25 samples at `f = 0.58`, with 15 mm of residual.
//! * Rapier integrates positions symplectically (`f = 1`) at
//!   `dt / (substeps · 4)`. Shrinking the step moves towards the continuous
//!   solution, and Java sits *below* it, so extra substeps make the absolute
//!   error worse. The measured sweep in
//!   `reports/testkit/java-parity.json` (`free_fall.integration.substep_sweep`)
//!   records 116.70 mm at 1 substep, 158.20 mm at 4 and 169.92 mm at 8; the
//!   shipped `substeps = 1` is the measured optimum of the 1..=8 range.
//!
//! [`profile_reference_model`] reproduces **our** samples to 0.4 mm (1.6 f32
//! ULP at y = 3000 m), so the residual is fully explained by the integration
//! profile, not by a bug. The mission's 5 mm check is kept as-is and **fails**
//! in the report; nothing was loosened. Open
//! `reports/workstreams/java-parity.md` for the accounting.
//!
//! # Provenance
//!
//! [`JAVA_FREE_FALL_SAMPLES`] is a literal copy of the oracle JSON; a test
//! (`tests/java_parity.rs`) re-reads the JSON and compares every tick, `y` and
//! `v_y` bit for bit, so a transcription error cannot survive CI.

use cogtopia_physics_api::{BlockCollider, BodyDesc, BodyId, BodyKind, ForceSink, StepConfig};
use glam::{DQuat, DVec3, IVec3};
use sable_core::{
    IntegrationProfile, SABLE_ANGULAR_DAMPING_PER_S, SABLE_GRAVITY_M_S2,
    SABLE_LINEAR_DAMPING_PER_S, SABLE_MASS_UNIT_KG, SABLE_STONE_DENSITY_KG_M3,
    SABLE_STONE_MASS_PER_BLOCK, SABLE_TERMINAL_VELOCITY_M_S, SableWorld,
};
use serde::{Deserialize, Serialize};

use crate::TestkitError;
use crate::report::{Check, CheckOp, SCHEMA_VERSION, Verdict};

/// Oracle file, relative to the testkit crate root (`crates/cogtopia-testkit`).
pub const JAVA_ORACLE_FILE: &str = "../../tests/java-oracles/sable_runtime.json";

/// Report file written by [`write_report`], inside `reports/testkit/`.
pub const REPORT_FILE: &str = "java-parity.json";

/// Java server tick rate, in Hz.
pub const JAVA_TICK_HZ: f64 = 20.0;

/// Java server tick, in seconds (0.05 s).
pub const JAVA_TICK_S: f64 = 1.0 / JAVA_TICK_HZ;

/// Our fixed 60 Hz steps between two Java ticks.
pub const RUST_STEPS_PER_JAVA_TICK: usize = 3;

/// Number of solver substeps Rapier 0.36 runs per step by default.
///
/// `IntegrationParameters::num_solver_iterations` defaults to 4 and the staged
/// solver uses it as its substep count. `sable-core` never changes it.
pub const RAPIER_SUBSTEPS_PER_STEP: usize = 4;

/// Outer Rapier steps per tick used by the Java replay.
///
/// The workstream analysis proposed 4, but the measured sweep in
/// `reports/testkit/java-parity.json` (`integration.substep_sweep`) shows every
/// extra substep makes the free-fall position **worse**: Rapier integrates
/// positions symplectically, so `substeps` pushes the trajectory towards the
/// continuous solution while the Java samples sit below it. The measured
/// optimum inside `1..=8` is 1, which is what ships; the velocity residual is
/// the same for every substep count because it only depends on the damping
/// recurrence.
pub const JAVA_INTEGRATION_SUBSTEPS: u32 = 1;

/// Whether the Java replay damps explicitly, once per tick.
pub const JAVA_EXPLICIT_DAMPING: bool = true;

/// The integration profile the parity scenario runs on.
pub const JAVA_INTEGRATION: IntegrationProfile = IntegrationProfile {
    substeps: JAVA_INTEGRATION_SUBSTEPS,
    explicit_damping: JAVA_EXPLICIT_DAMPING,
};

/// The oracle's capture date (UTC).
pub const JAVA_ORACLE_CAPTURED_UTC: &str = "2026-11-19";

/// Sable version measured by the oracle.
pub const JAVA_SABLE_VERSION: &str = "2.0.3";

/// First eight hex digits of the Sable JAR's SHA-256.
pub const JAVA_SABLE_JAR_SHA256_PREFIX: &str = "da6c3b66";

/// Spawn altitude of the free-fall block's centre of mass, in metres.
pub const FREE_FALL_START_Y_M: f64 = 3000.0;

/// Mission tolerance on a free-fall position sample, in metres.
pub const FREE_FALL_POSITION_TOLERANCE_M: f64 = 0.005;

/// Mission tolerance on a free-fall velocity sample, relative to the Java value.
pub const FREE_FALL_VELOCITY_RELATIVE_TOLERANCE: f64 = 0.01;

/// Tolerance of the pure-Rapier recurrence against the real `SableWorld`, in m.
///
/// f32 positions at y ≈ 3000 m have a 0.24 mm ULP, so 1 mm is four ULP.
pub const RAPIER_MODEL_POSITION_TOLERANCE_M: f64 = 0.001;

/// Tolerance of the pure-Rapier recurrence against the real `SableWorld`, in m/s.
pub const RAPIER_MODEL_VELOCITY_TOLERANCE_M_S: f64 = 0.001;

/// Side of the stone platform, in blocks (7 × 7 × 1).
pub const STONE_PLATFORM_SIDE_BLOCKS: i32 = 7;

/// Number of blocks in the 7 × 7 × 1 stone platform.
pub const STONE_PLATFORM_BLOCK_COUNT: usize = 49;

/// Mass of the platform in Sable mass units: 49 blocks × 2.0.
pub const STONE_PLATFORM_MASS_UNITS: f64 = 98.0;

/// Mass of the platform in the profile's numeric kilograms: 98 units × 1.0.
pub const STONE_PLATFORM_MASS_KG: f64 = 98.0;

/// Impulse applied through the centre of mass in the linear test, in N·s.
pub const LINEAR_IMPULSE_N_S: f64 = 98.0;

/// Δv measured by the Java runtime for that impulse, in m/s.
pub const LINEAR_IMPULSE_JAVA_DELTA_V_M_S: f64 = 1.0;

/// Contract tolerance on the linear impulse, relative.
pub const LINEAR_IMPULSE_RELATIVE_TOLERANCE: f64 = 0.005;

/// Tolerance on any measured mass, relative.
pub const MASS_RELATIVE_TOLERANCE: f64 = 0.001;

/// Inertia about the platform x axis, in kg·m² (cube + Huygens model; the
/// Java runtime prints its numeric value 408.333).
pub const JAVA_INERTIA_X_KG_M2: f64 = 408.334;

/// Inertia about the platform y axis, in kg·m² (cube + Huygens model; the
/// Java runtime prints its numeric value 800.333).
pub const JAVA_INERTIA_Y_KG_M2: f64 = 800.335;

/// Inertia about the platform z axis, in kg·m² (cube + Huygens model; the
/// Java runtime prints its numeric value 408.333).
pub const JAVA_INERTIA_Z_KG_M2: f64 = 408.335;

/// Tolerance on the inertia tensor, relative (0.1 %).
pub const INERTIA_RELATIVE_TOLERANCE: f64 = 0.001;

/// Tolerance on a centre-of-mass component, in metres.
pub const COM_TOLERANCE_M: f64 = 0.001;

/// Top face of the Java flat world, in metres (`4× stone + 1× grass`).
pub const REST_TERRAIN_SURFACE_Y_M: f64 = -59.0;

/// Terrain block layer: blocks at y = −60 have their top face at −59.
pub const REST_TERRAIN_BLOCK_Y: i32 = -60;

/// Terrain side, in blocks (9 × 9 gives a one-block margin around the platform).
pub const REST_TERRAIN_SIDE_BLOCKS: i32 = 9;

/// Platform block layer: blocks at y = −59 sit on the −59 surface.
pub const REST_PLATFORM_BLOCK_Y: i32 = -59;

/// Centre-of-mass altitude of a platform flush on the surface, in metres.
pub const REST_PLATFORM_FLUSH_COM_Y_M: f64 = -58.5;

/// Java tick of the first rest sample (20 ticks = 1 s).
pub const REST_SETTLE_TICKS: u32 = 20;

/// Java tick of the second rest sample (600 ticks = 30 s).
pub const REST_TOTAL_TICKS: u32 = 600;

/// Our steps for [`REST_SETTLE_TICKS`] (60).
pub const REST_SETTLE_STEPS: usize = 60;

/// Our steps for [`REST_TOTAL_TICKS`] (1 800).
pub const REST_TOTAL_STEPS: usize = 1_800;

/// Java COM altitude after 20 ticks, in metres.
pub const JAVA_REST_SETTLED_Y_M: f64 = -58.502_510_070_800_78;

/// Java COM altitude after 600 ticks, in metres.
pub const JAVA_REST_AFTER_600_Y_M: f64 = -58.502_388_000_488_28;

/// Java penetration under the platform after settling, in metres.
pub const JAVA_REST_PENETRATION_M: f64 = 0.002_51;

/// Java 3-D drift over 600 ticks, in metres.
pub const JAVA_REST_DRIFT_M: f64 = 0.000_122;

/// Mission tolerance on a rest position sample, in metres.
pub const REST_POSITION_TOLERANCE_M: f64 = 0.005;

/// Mission tolerance on the 600-tick drift, in metres.
pub const REST_DRIFT_TOLERANCE_M: f64 = 0.001;

/// The oracle's four-block asymmetric COM geometry, in world blocks.
pub const JAVA_COM_BLOCKS: [IVec3; 4] = [
    IVec3::new(20, -59, 20),
    IVec3::new(21, -59, 20),
    IVec3::new(22, -59, 20),
    IVec3::new(22, -58, 20),
];

/// Body-frame origin of the asymmetric COM geometry.
pub const JAVA_COM_ORIGIN: IVec3 = IVec3::new(20, -59, 20);

/// Java `Position` (centre of mass) of that assembly, in world metres.
pub const JAVA_COM_WORLD_M: [f64; 3] = [21.75, -58.25, 20.5];

/// Java mass of the asymmetric assembly, in Sable mass units.
pub const JAVA_COM_MASS_UNITS: f64 = 8.0;

/// One free-fall sample measured by the Java oracle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct JavaFreeFallSample {
    /// Server tick since the drop, 1-based and odd (1, 3, …, 49).
    pub tick: u32,
    /// Centre-of-mass altitude reported by `/sable info`, in metres.
    pub y_m: f64,
    /// Linear velocity reported by `/sable info`, in m/s.
    pub vy_m_s: f64,
}

/// FNV-1a 64 of the embedded samples, pinned as a transcription checksum.
///
/// The byte stream is, per sample, `tick` as `u32` little-endian followed by
/// the `f64` bits of `y` and `v_y` as `u64` little-endian. The test recomputes
/// it from [`JAVA_FREE_FALL_SAMPLES`]; when the oracle JSON is available (Vault
/// checkout) the test compares every value bit for bit instead.
pub const JAVA_FREE_FALL_SAMPLES_FNV1A64: u64 = 0x2927_e57b_dca3_30bf;

/// The oracle's 25 free-fall samples, copied verbatim from
/// `tests/java-oracles/sable_runtime.json` (`scenarios.free_fall.samples`).
pub const JAVA_FREE_FALL_SAMPLES: [JavaFreeFallSample; 25] = [
    JavaFreeFallSample {
        tick: 1,
        y_m: 2999.985595703125,
        vy_m_s: -0.5475360155105591,
    },
    JavaFreeFallSample {
        tick: 3,
        y_m: 2999.87451171875,
        vy_m_s: -1.6352614164352417,
    },
    JavaFreeFallSample {
        tick: 5,
        y_m: 2999.655029296875,
        vy_m_s: -2.7132606506347656,
    },
    JavaFreeFallSample {
        tick: 7,
        y_m: 2999.328125,
        vy_m_s: -3.7816216945648193,
    },
    JavaFreeFallSample {
        tick: 9,
        y_m: 2998.89453125,
        vy_m_s: -4.840438365936279,
    },
    JavaFreeFallSample {
        tick: 11,
        y_m: 2998.355224609375,
        vy_m_s: -5.889791488647461,
    },
    JavaFreeFallSample {
        tick: 13,
        y_m: 2997.71142578125,
        vy_m_s: -6.9297637939453125,
    },
    JavaFreeFallSample {
        tick: 15,
        y_m: 2996.96337890625,
        vy_m_s: -7.960439205169678,
    },
    JavaFreeFallSample {
        tick: 17,
        y_m: 2996.11279296875,
        vy_m_s: -8.981900215148926,
    },
    JavaFreeFallSample {
        tick: 19,
        y_m: 2995.160400390625,
        vy_m_s: -9.994230270385742,
    },
    JavaFreeFallSample {
        tick: 21,
        y_m: 2994.106689453125,
        vy_m_s: -10.997509956359863,
    },
    JavaFreeFallSample {
        tick: 23,
        y_m: 2992.952880859375,
        vy_m_s: -11.9918212890625,
    },
    JavaFreeFallSample {
        tick: 25,
        y_m: 2991.699951171875,
        vy_m_s: -12.977243423461914,
    },
    JavaFreeFallSample {
        tick: 27,
        y_m: 2990.348876953125,
        vy_m_s: -13.953856468200684,
    },
    JavaFreeFallSample {
        tick: 29,
        y_m: 2988.900146484375,
        vy_m_s: -14.921738624572754,
    },
    JavaFreeFallSample {
        tick: 31,
        y_m: 2987.354736328125,
        vy_m_s: -15.880967140197754,
    },
    JavaFreeFallSample {
        tick: 33,
        y_m: 2985.713623046875,
        vy_m_s: -16.831621170043945,
    },
    JavaFreeFallSample {
        tick: 35,
        y_m: 2983.977783203125,
        vy_m_s: -17.77377700805664,
    },
    JavaFreeFallSample {
        tick: 37,
        y_m: 2982.148193359375,
        vy_m_s: -18.707509994506836,
    },
    JavaFreeFallSample {
        tick: 39,
        y_m: 2980.22509765625,
        vy_m_s: -19.632896423339844,
    },
    JavaFreeFallSample {
        tick: 41,
        y_m: 2978.209716796875,
        vy_m_s: -20.55000877380371,
    },
    JavaFreeFallSample {
        tick: 43,
        y_m: 2976.102783203125,
        vy_m_s: -21.45892333984375,
    },
    JavaFreeFallSample {
        tick: 45,
        y_m: 2973.905029296875,
        vy_m_s: -22.359712600708008,
    },
    JavaFreeFallSample {
        tick: 47,
        y_m: 2971.617431640625,
        vy_m_s: -23.25244903564453,
    },
    JavaFreeFallSample {
        tick: 49,
        y_m: 2969.2412109375,
        vy_m_s: -24.137205123901367,
    },
];

/// Source metadata recorded in the report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JavaOracleSource {
    /// Oracle file that carries the measured values.
    pub oracle_file: String,
    /// Capture date, UTC.
    pub captured_utc: String,
    /// Sable version.
    pub sable_version: String,
    /// First eight hex digits of the Sable JAR SHA-256.
    pub sable_jar_sha256_prefix: String,
    /// Caveats a reader must keep in mind.
    pub notes: Vec<String>,
}

/// One of the two engine profiles recorded in the report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileReport {
    /// Profile name.
    pub name: String,
    /// Gravity, in m/s² (positive magnitude).
    pub gravity_m_s2: f64,
    /// Linear damping, in s⁻¹.
    pub linear_damping_per_s: f64,
    /// Stone mass, in mass units per full block.
    pub stone_mass_per_block_units: f64,
    /// Stone density, in kg/m³.
    pub stone_density_kg_m3: f64,
    /// Why this profile exists and who uses it.
    pub note: String,
}

/// One paired Java/Rust free-fall sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FreeFallSampleReport {
    /// Java server tick.
    pub java_tick: u32,
    /// Our step counter (3 steps per Java tick).
    pub rust_step: usize,
    /// Simulated time, in seconds.
    pub t_s: f64,
    /// Java COM altitude, in metres.
    pub java_y_m: f64,
    /// Rust COM altitude, in metres.
    pub rust_y_m: f64,
    /// `rust_y - java_y`, in metres.
    pub position_error_m: f64,
    /// Java linear velocity, in m/s.
    pub java_vy_m_s: f64,
    /// Rust linear velocity, in m/s.
    pub rust_vy_m_s: f64,
    /// `rust_vy - java_vy`, in m/s.
    pub velocity_error_m_s: f64,
    /// `|velocity_error| / |java_vy|`.
    pub velocity_relative_error: f64,
}

/// Pure-recurrence check that explains the shipped trajectory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RapierModelReport {
    /// Outer Rapier steps per tick from the integration profile.
    pub outer_substeps: u32,
    /// Whether damping is applied explicitly once per tick.
    pub explicit_damping: bool,
    /// Rapier's own solver substeps per outer step (`num_solver_iterations`).
    pub substeps_per_step: usize,
    /// Damping factor per tick: `1 − d·dt` (explicit) or `1/(1 + d·dt)`.
    pub damping_factor_per_step: f64,
    /// Largest `|model_y - rust_y|`, in metres.
    pub max_position_error_m: f64,
    /// Largest `|model_v - rust_v|`, in m/s.
    pub max_velocity_error_m_s: f64,
    /// Position tolerance, in metres.
    pub position_tolerance_m: f64,
    /// Velocity tolerance, in m/s.
    pub velocity_tolerance_m_s: f64,
    /// Explanation shown to the reader.
    pub note: String,
    /// Checks generated from the recurrence comparison.
    pub checks: Vec<Check>,
}

/// The integration profile the scenario runs on, and the evidence for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationReport {
    /// Outer Rapier steps per tick.
    pub substeps: u32,
    /// Whether damping is explicit (once per tick) or Rapier's implicit.
    pub explicit_damping: bool,
    /// Our fixed tick, in seconds.
    pub tick_dt_s: f64,
    /// One outer Rapier step, in seconds (`tick_dt / substeps`).
    pub internal_step_s: f64,
    /// One Rapier position update, in seconds
    /// (`internal_step / num_solver_iterations`).
    pub rapier_position_step_s: f64,
    /// Formula the world applies, as text.
    pub damping_recurrence: String,
    /// Measured free-fall position residual of every candidate profile.
    pub substep_sweep: Vec<SubstepSweepEntry>,
    /// Why this profile was chosen.
    pub note: String,
}

/// One measured candidate in [`IntegrationReport::substep_sweep`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubstepSweepEntry {
    /// Outer Rapier steps per tick.
    pub substeps: u32,
    /// Whether damping is explicit.
    pub explicit_damping: bool,
    /// Largest position error against the 25 Java samples, in metres.
    pub max_position_error_m: f64,
    /// Largest velocity error relative to the Java sample.
    pub max_velocity_relative_error: f64,
}

/// Free-fall comparison result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FreeFallReport {
    /// The integration profile and its measured justification.
    pub integration: IntegrationReport,
    /// Java tick, in seconds.
    pub java_tick_s: f64,
    /// Our fixed step, in seconds.
    pub rust_dt_s: f64,
    /// Our steps between two Java ticks.
    pub rust_steps_per_java_tick: usize,
    /// Spawn COM altitude, in metres.
    pub start_y_m: f64,
    /// Rust mass of the block, in kg (f32-rounded by Rapier).
    pub rust_mass_kg: f64,
    /// Java mass of the block, in the profile's numeric kg (2.0 units × 1.0).
    pub java_mass_kg: f64,
    /// The 25 paired samples.
    pub samples: Vec<FreeFallSampleReport>,
    /// Largest absolute position error, in metres.
    pub max_position_error_m: f64,
    /// RMS position error, in metres.
    pub rms_position_error_m: f64,
    /// Largest absolute velocity error, in m/s.
    pub max_velocity_error_m_s: f64,
    /// RMS velocity error, in m/s.
    pub rms_velocity_error_m_s: f64,
    /// Largest velocity error relative to the Java value.
    pub max_velocity_relative_error: f64,
    /// Fall distance over the sample window, in metres.
    pub drop_m: f64,
    /// `max_position_error_m / drop_m`.
    pub max_position_error_relative_to_drop: f64,
    /// Mission position tolerance, in metres.
    pub position_tolerance_m: f64,
    /// Mission velocity tolerance, relative.
    pub velocity_relative_tolerance: f64,
    /// Pure-recurrence explanation of the Rust trajectory.
    pub rapier_model: RapierModelReport,
    /// Checks generated from the comparison.
    pub checks: Vec<Check>,
}

/// Linear-impulse result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinearImpulseReport {
    /// Platform block count.
    pub block_count: usize,
    /// Platform mass measured by Rapier, in kg.
    pub mass_kg: f64,
    /// Platform mass in Sable mass units.
    pub mass_units: f64,
    /// Impulse applied through the centre of mass, in N·s.
    pub impulse_n_s: f64,
    /// Δv measured by the Java runtime, in m/s.
    pub java_delta_v_m_s: f64,
    /// Δv measured in the Rust replay, in m/s.
    pub measured_delta_v_m_s: f64,
    /// `|measured - java| / |java|`.
    pub relative_error: f64,
    /// `J / m`, the undamped expectation, in m/s.
    pub expected_without_damping_m_s: f64,
    /// Rapier's implicit per-tick damping factor, `1/(1 + d·dt)`, for reference.
    pub damping_factor_per_tick: f64,
    /// Whether that factor lands on the velocity created by this tick's impulse.
    pub damping_applied_to_impulse: bool,
    /// The Δv this profile's scheme predicts, in m/s.
    pub expected_delta_v_m_s: f64,
    /// Contract tolerance.
    pub tolerance_relative: f64,
    /// Explanation shown to the reader.
    pub note: String,
    /// Checks generated from the measurement.
    pub checks: Vec<Check>,
}

/// Inertia and centre-of-mass result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InertiaReport {
    /// Platform block count.
    pub block_count: usize,
    /// Platform mass measured by Rapier, in kg.
    pub mass_kg: f64,
    /// Platform mass expected from 98 units, in kg.
    pub mass_expected_kg: f64,
    /// Relative mass error.
    pub mass_relative_error: f64,
    /// Body-local centre of mass measured by Rapier, in metres.
    pub com_local_m: [f64; 3],
    /// Expected body-local centre of mass, in metres.
    pub com_expected_local_m: [f64; 3],
    /// Distance between the two, in metres.
    pub com_error_m: f64,
    /// Principal inertia about the centre of mass, in kg·m², x/y/z.
    pub inertia_kg_m2: [f64; 3],
    /// The same inertia in the oracle's units (mass unit × block²), x/y/z.
    pub inertia_mass_units_block2: [f64; 3],
    /// Java cube + Huygens prediction, in kg·m², x/y/z.
    pub inertia_expected_kg_m2: [f64; 3],
    /// The cube + Huygens prediction in mass-unit·block² (408.334 / 800.335 /
    /// 408.335 at one mass unit = 1.0; Java prints its numeric 408.333 / 800.333
    /// / 408.333).
    pub inertia_expected_mass_units_block2: [f64; 3],
    /// Relative error per axis.
    pub inertia_relative_errors: [f64; 3],
    /// Largest relative error.
    pub max_inertia_relative_error: f64,
    /// Mass of the oracle's asymmetric four-block assembly, in kg.
    pub asymmetric_mass_kg: f64,
    /// Rapier world COM of that assembly, in metres.
    pub asymmetric_com_world_m: [f64; 3],
    /// Java `Position` of that assembly, in metres.
    pub asymmetric_com_java_world_m: [f64; 3],
    /// Distance between the two, in metres.
    pub asymmetric_com_error_m: f64,
    /// Tolerance on mass, relative.
    pub mass_tolerance_relative: f64,
    /// Tolerance on a COM component, in metres.
    pub com_tolerance_m: f64,
    /// Tolerance on an inertia axis, relative.
    pub inertia_tolerance_relative: f64,
    /// Checks generated from the measurement.
    pub checks: Vec<Check>,
}

/// One rest sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RestSampleReport {
    /// Our step counter.
    pub rust_step: usize,
    /// Equivalent Java tick.
    pub java_tick: u32,
    /// Simulated time, in seconds.
    pub t_s: f64,
    /// COM altitude, in metres.
    pub y_m: f64,
    /// Vertical velocity, in m/s.
    pub vertical_velocity_m_s: f64,
    /// Whether Rapier put the body to sleep.
    pub asleep: bool,
}

/// Rest-on-terrain result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RestReport {
    /// Terrain top face, in metres.
    pub terrain_surface_y_m: f64,
    /// COM altitude of a platform flush on the surface, in metres.
    pub platform_flush_com_y_m: f64,
    /// Sample after 20 Java ticks.
    pub settled: RestSampleReport,
    /// Sample after 600 Java ticks.
    pub after_600_ticks: RestSampleReport,
    /// Java COM altitude after 20 ticks, in metres.
    pub java_settled_y_m: f64,
    /// Java COM altitude after 600 ticks, in metres.
    pub java_after_600_ticks_y_m: f64,
    /// Our penetration below the flush COM, in metres.
    pub penetration_m: f64,
    /// Java penetration, in metres.
    pub java_penetration_m: f64,
    /// `|penetration - java_penetration|`, in metres.
    pub penetration_delta_m: f64,
    /// `|y_settled - java_settled|`, in metres.
    pub position_error_settled_m: f64,
    /// `|y_600 - java_600|`, in metres.
    pub position_error_600_ticks_m: f64,
    /// 3-D drift between the two samples, in metres.
    pub drift_600_ticks_m: f64,
    /// Java 3-D drift, in metres.
    pub java_drift_600_ticks_m: f64,
    /// Steps with a non-finite body state.
    pub non_finite_observations: usize,
    /// Mission position tolerance, in metres.
    pub position_tolerance_m: f64,
    /// Mission drift tolerance, in metres.
    pub drift_tolerance_m: f64,
    /// Checks generated from the measurement.
    pub checks: Vec<Check>,
}

/// Honest accounting of the free-fall residual.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResidualReport {
    /// Largest position error, in metres.
    pub position_error_m: f64,
    /// Position error as a fraction of the fall distance.
    pub position_error_relative_to_drop: f64,
    /// Position error the shipped default profile measured, in metres.
    pub default_profile_position_error_m: f64,
    /// `position_error_m - default_profile_position_error_m`, in metres.
    /// Positive means the opt-in profile is slightly worse in absolute
    /// position while being twice as close in velocity.
    pub position_error_delta_vs_default_m: f64,
    /// Trapezoidal integral of `rust_vy - java_vy` over the samples, in metres:
    /// the part of the position offset the velocity shortfall explains alone.
    pub velocity_bias_integral_m: f64,
    /// Position residual left after removing [`Self::velocity_bias_integral_m`],
    /// in metres; this is the integration-order part.
    pub position_error_after_velocity_bias_m: f64,
    /// Mission position tolerance, in metres (not loosened).
    pub position_tolerance_m: f64,
    /// Whether the mission position check passed.
    pub position_check_passed: bool,
    /// Largest relative velocity error.
    pub velocity_relative_error: f64,
    /// Largest relative velocity error of the shipped default profile.
    pub default_profile_velocity_relative_error: f64,
    /// Mission velocity tolerance (not loosened).
    pub velocity_relative_tolerance: f64,
    /// Whether the mission velocity check passed.
    pub velocity_check_passed: bool,
    /// Causes established by measurement.
    pub explained_causes: Vec<String>,
    /// Part of the residual that no available model explains.
    pub unexplained: Vec<String>,
    /// What a future core change should expose.
    pub proposed_fix: Vec<String>,
}

/// Full `java-parity.json` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JavaParityReport {
    /// Report schema version.
    pub schema: u32,
    /// Scenario name.
    pub scenario: String,
    /// Oracle provenance.
    pub source: JavaOracleSource,
    /// The two mass/gravity profiles.
    pub profiles: Vec<ProfileReport>,
    /// Free-fall comparison.
    pub free_fall: FreeFallReport,
    /// Linear-impulse comparison.
    pub linear_impulse: LinearImpulseReport,
    /// Inertia and centre-of-mass comparison.
    pub inertia: InertiaReport,
    /// Rest-on-terrain comparison.
    pub rest: RestReport,
    /// Residual accounting.
    pub residual: ResidualReport,
    /// Every check, in report order.
    pub checks: Vec<Check>,
    /// Aggregate verdict.
    pub verdict: Verdict,
}

/// A fresh world with the Java runtime profile: 60 Hz, one fixed step per
/// [`SableWorld::advance`], gravity −10.951 m/s², and the opt-in
/// [`JAVA_INTEGRATION`] scheme (explicit damping, `JAVA_INTEGRATION_SUBSTEPS`
/// internal steps).
pub fn java_world() -> SableWorld {
    java_world_with(JAVA_INTEGRATION)
}

/// [`java_world`] with an arbitrary integration profile, for the sweep that
/// justifies [`JAVA_INTEGRATION`].
pub fn java_world_with(profile: IntegrationProfile) -> SableWorld {
    SableWorld::new(StepConfig {
        dt: crate::FIXED_DT,
        max_substeps: 1,
        gravity: DVec3::new(0.0, -SABLE_GRAVITY_M_S2, 0.0),
    })
    .with_integration(profile)
}

/// A stone block collider with the profile's 2.0 numeric density.
fn stone_block(block: IVec3, origin: IVec3) -> BlockCollider {
    BlockCollider::cube(block, origin, SABLE_STONE_DENSITY_KG_M3)
}

/// A dynamic stone body descriptor with the Java damping profile.
///
/// CCD is disabled on purpose: the oracle observed no CCD (§3.12 of the
/// workstream report), and enabling it lets Rapier split a step into up to
/// `max_ccd_substeps` passes, which would change the trajectory. The free-fall
/// body reaches 24 m/s, fast enough to trip CCD against terrain.
fn stone_body_desc(origin: IVec3, blocks: &[IVec3], translation: DVec3) -> BodyDesc {
    BodyDesc {
        kind: BodyKind::Dynamic,
        subworld: None,
        translation,
        rotation: DQuat::IDENTITY,
        linear_velocity: DVec3::ZERO,
        angular_velocity: DVec3::ZERO,
        blocks: blocks
            .iter()
            .map(|block| stone_block(*block, origin))
            .collect(),
        mass_override: None,
        linear_damping: SABLE_LINEAR_DAMPING_PER_S,
        angular_damping: SABLE_ANGULAR_DAMPING_PER_S,
        gravity_scale: 1.0,
        ccd: false,
    }
}

/// The 7 × 7 × 1 stone platform blocks, in local block coordinates.
fn platform_blocks() -> Vec<IVec3> {
    let half = STONE_PLATFORM_SIDE_BLOCKS / 2;
    let mut blocks = Vec::with_capacity(STONE_PLATFORM_BLOCK_COUNT);
    for x in -half..=half {
        for z in -half..=half {
            blocks.push(IVec3::new(x, REST_PLATFORM_BLOCK_Y, z));
        }
    }
    blocks
}

/// Spawns the 7 × 7 × 1 platform with its body-frame origin on the
/// `(−3, −59, −3)` block, so the local COM is `(3.5, 0.5, 3.5)`.
fn spawn_stone_platform(
    world: &mut SableWorld,
    translation: DVec3,
) -> Result<BodyId, TestkitError> {
    let origin = IVec3::new(
        -(STONE_PLATFORM_SIDE_BLOCKS / 2),
        REST_PLATFORM_BLOCK_Y,
        -(STONE_PLATFORM_SIDE_BLOCKS / 2),
    );
    let blocks = platform_blocks();
    let body = world.spawn_body(stone_body_desc(origin, &blocks, translation))?;
    Ok(body)
}

/// Whether every numeric field of a body state is finite.
fn state_is_finite(state: &cogtopia_physics_api::BodyState) -> bool {
    state.translation.is_finite()
        && state.rotation.is_finite()
        && state.linear_velocity.is_finite()
        && state.angular_velocity.is_finite()
        && state.mass.is_finite()
}

/// The shipped Rapier 0.36 trajectory as a pure `f64` recurrence, for the
/// profile the parity scenario runs.
///
/// The recurrence mirrors [`sable_core::SableWorld`] exactly:
///
/// * `substeps · 4` position updates of `dt / (substeps · 4)` per tick, where
///   the 4 is Rapier's own `num_solver_iterations`;
/// * explicit damping `v · (1 − d·dt)` before the updates when the profile
///   asks for it, otherwise one implicit `v / (1 + d·dt)` per tick.
///
/// It exists to prove that the Rust trajectory in [`free_fall`] is exactly the
/// engine's scheme: if the two diverge, the report's diagnosis is stale.
pub fn profile_reference_model(profile: IntegrationProfile) -> Vec<(f64, f64)> {
    let profile = profile.clamped();
    let dt = crate::FIXED_DT;
    let internal_steps = profile.substeps as usize * RAPIER_SUBSTEPS_PER_STEP;
    let substep = dt / internal_steps as f64;
    let damping = 1.0 + SABLE_LINEAR_DAMPING_PER_S * dt;
    let mut y = FREE_FALL_START_Y_M;
    let mut v = 0.0;
    let mut samples = Vec::with_capacity(JAVA_FREE_FALL_SAMPLES.len());
    let last_tick = JAVA_FREE_FALL_SAMPLES
        .last()
        .map_or(0, |sample| sample.tick);
    for tick in 1..=last_tick {
        for _ in 0..RUST_STEPS_PER_JAVA_TICK {
            if profile.explicit_damping {
                v *= 1.0 - SABLE_LINEAR_DAMPING_PER_S * dt;
            }
            for _ in 0..internal_steps {
                v -= SABLE_GRAVITY_M_S2 * substep;
                y += v * substep;
            }
            if !profile.explicit_damping {
                v /= damping;
            }
        }
        if tick % 2 == 1 {
            samples.push((y, v));
        }
    }
    samples
}

/// [`profile_reference_model`] for the profile the scenario ships.
pub fn rapier_reference_model() -> Vec<(f64, f64)> {
    profile_reference_model(JAVA_INTEGRATION)
}

/// Replays the oracle's free-fall scene on the shipped profile and compares it
/// with the 25 samples, including the measured substep sweep.
pub fn free_fall() -> Result<FreeFallReport, TestkitError> {
    let mut report = free_fall_with(JAVA_INTEGRATION)?;
    report.integration.substep_sweep = substep_sweep()?;
    Ok(report)
}

/// Measures the free-fall residual of every candidate profile.
///
/// The first row is the shipped default (one step, Rapier implicit damping);
/// the others are the explicit recurrence with 1 to
/// [`MAX_SUBSTEPS`](sable_core::MAX_SUBSTEPS) outer steps. The report carries
/// the table so the choice of [`JAVA_INTEGRATION`] is auditable rather than
/// asserted.
pub fn substep_sweep() -> Result<Vec<SubstepSweepEntry>, TestkitError> {
    let candidates = std::iter::once((1u32, false))
        .chain((1..=sable_core::MAX_SUBSTEPS).map(|substeps| (substeps, true)));
    let mut rows = Vec::with_capacity(1 + sable_core::MAX_SUBSTEPS as usize);
    for (substeps, explicit_damping) in candidates {
        let report = free_fall_with(IntegrationProfile::new(substeps, explicit_damping))?;
        rows.push(SubstepSweepEntry {
            substeps: report.integration.substeps,
            explicit_damping,
            max_position_error_m: report.max_position_error_m,
            max_velocity_relative_error: report.max_velocity_relative_error,
        });
    }
    Ok(rows)
}

/// [`free_fall`] on an arbitrary integration profile; used by the sweep that
/// justifies [`JAVA_INTEGRATION`].
pub fn free_fall_with(profile: IntegrationProfile) -> Result<FreeFallReport, TestkitError> {
    let profile = profile.clamped();
    let mut world = java_world_with(profile);
    // Body origin on the block's minimum corner; the COM is +0.5 m on every
    // axis, so this puts it exactly at (0, 3000, 0).
    let translation = DVec3::new(-0.5, FREE_FALL_START_Y_M - 0.5, -0.5);
    let body = world.spawn_body(stone_body_desc(IVec3::ZERO, &[IVec3::ZERO], translation))?;
    let rust_mass_kg = world
        .body_mass_properties(body)
        .map_or(f64::NAN, |properties| properties.mass);

    let model = profile_reference_model(profile);
    if model.len() != JAVA_FREE_FALL_SAMPLES.len() {
        return Err(TestkitError::Invariant(
            "reference model does not cover every Java tick",
        ));
    }

    let mut step = 0usize;
    let mut samples = Vec::with_capacity(JAVA_FREE_FALL_SAMPLES.len());
    let mut max_position_error_m: f64 = 0.0;
    let mut max_velocity_error_m_s: f64 = 0.0;
    let mut max_velocity_relative_error: f64 = 0.0;
    let mut position_square_sum = 0.0;
    let mut velocity_square_sum = 0.0;
    let mut model_position_error_m: f64 = 0.0;
    let mut model_velocity_error_m_s: f64 = 0.0;

    for (index, java) in JAVA_FREE_FALL_SAMPLES.iter().enumerate() {
        let target_step = java.tick as usize * RUST_STEPS_PER_JAVA_TICK;
        while step < target_step {
            let advanced = world.advance(crate::FIXED_DT);
            if advanced != 1 {
                return Err(TestkitError::Invariant(
                    "free fall advance did not run exactly one step",
                ));
            }
            step += 1;
        }

        let state = world
            .state(body)
            .ok_or(TestkitError::Invariant("free-fall body lost its state"))?;
        if !state_is_finite(&state) {
            return Err(TestkitError::Invariant("free-fall state is not finite"));
        }
        let com = world
            .centre_of_mass(body)
            .ok_or(TestkitError::Invariant("free-fall body lost its COM"))?;

        let position_error_m = com.y - java.y_m;
        let velocity_error_m_s = state.linear_velocity.y - java.vy_m_s;
        let velocity_relative_error = if java.vy_m_s == 0.0 {
            f64::INFINITY
        } else {
            velocity_error_m_s.abs() / java.vy_m_s.abs()
        };

        max_position_error_m = max_position_error_m.max(position_error_m.abs());
        max_velocity_error_m_s = max_velocity_error_m_s.max(velocity_error_m_s.abs());
        max_velocity_relative_error = max_velocity_relative_error.max(velocity_relative_error);
        position_square_sum += position_error_m * position_error_m;
        velocity_square_sum += velocity_error_m_s * velocity_error_m_s;

        let (model_y, model_v) = model[index];
        model_position_error_m = model_position_error_m.max((model_y - com.y).abs());
        model_velocity_error_m_s =
            model_velocity_error_m_s.max((model_v - state.linear_velocity.y).abs());

        samples.push(FreeFallSampleReport {
            java_tick: java.tick,
            rust_step: step,
            t_s: world.time(),
            java_y_m: java.y_m,
            rust_y_m: com.y,
            position_error_m,
            java_vy_m_s: java.vy_m_s,
            rust_vy_m_s: state.linear_velocity.y,
            velocity_error_m_s,
            velocity_relative_error,
        });
    }

    let count = samples.len() as f64;
    let last = samples
        .last()
        .ok_or(TestkitError::Invariant("free fall produced no samples"))?;
    let drop_m = FREE_FALL_START_Y_M - last.java_y_m;
    let tick_dt = crate::FIXED_DT;
    let internal_step_s = profile.internal_dt(tick_dt);
    let integration = IntegrationReport {
        substeps: profile.substeps,
        explicit_damping: profile.explicit_damping,
        tick_dt_s: tick_dt,
        internal_step_s,
        rapier_position_step_s: internal_step_s / RAPIER_SUBSTEPS_PER_STEP as f64,
        damping_recurrence: if profile.explicit_damping {
            "v <- v * (1 - d*dt_tick), once per tick, before the internal steps; Rapier damping is 0 and BodyDesc keeps d.".to_owned()
        } else {
            "v <- v / (1 + d*h) per Rapier substep of h = dt_tick / (substeps * 4) (Rapier implicit).".to_owned()
        },
        substep_sweep: Vec::new(),
        note: if profile.explicit_damping {
            "Java damping is the explicit recurrence v' = v(1 - d*dt) + g*dt; this profile applies the same recurrence once per 60 Hz tick and lets Rapier integrate only gravity and positions. It removes the implicit-damping bias but not the position-order term.".to_owned()
        } else {
            "Rapier's implicit damping 1/(1 + d*dt) once per tick; this is the shipped default and is kept as the sweep baseline.".to_owned()
        },
    };
    let rapier_model = RapierModelReport {
        outer_substeps: profile.substeps,
        explicit_damping: profile.explicit_damping,
        substeps_per_step: RAPIER_SUBSTEPS_PER_STEP,
        damping_factor_per_step: if profile.explicit_damping {
            1.0 - SABLE_LINEAR_DAMPING_PER_S * tick_dt
        } else {
            1.0 / (1.0 + SABLE_LINEAR_DAMPING_PER_S * tick_dt)
        },
        max_position_error_m: model_position_error_m,
        max_velocity_error_m_s: model_velocity_error_m_s,
        position_tolerance_m: RAPIER_MODEL_POSITION_TOLERANCE_M,
        velocity_tolerance_m_s: RAPIER_MODEL_VELOCITY_TOLERANCE_M_S,
        note: format!(
            "Pure f64 recurrence of the installed profile: {} outer step(s) per tick, 4 Rapier position updates each (symplectic at dt/{}), and {} damping. It reproduces the real SableWorld samples within f32 quantization, so the free-fall trajectory is understood.",
            profile.substeps,
            profile.substeps as usize * RAPIER_SUBSTEPS_PER_STEP,
            if profile.explicit_damping {
                "explicit 1 - d*dt"
            } else {
                "implicit 1/(1 + d*dt)"
            }
        ),
        checks: vec![
            Check::new(
                "rapier_model_position",
                model_position_error_m,
                CheckOp::Lt,
                RAPIER_MODEL_POSITION_TOLERANCE_M,
            ),
            Check::new(
                "rapier_model_velocity",
                model_velocity_error_m_s,
                CheckOp::Lt,
                RAPIER_MODEL_VELOCITY_TOLERANCE_M_S,
            ),
        ],
    };

    let checks = vec![
        Check::new(
            "free_fall_position_max",
            max_position_error_m,
            CheckOp::Lt,
            FREE_FALL_POSITION_TOLERANCE_M,
        ),
        Check::new(
            "free_fall_velocity_relative_max",
            max_velocity_relative_error,
            CheckOp::Lt,
            FREE_FALL_VELOCITY_RELATIVE_TOLERANCE,
        ),
    ];

    Ok(FreeFallReport {
        integration,
        java_tick_s: JAVA_TICK_S,
        rust_dt_s: crate::FIXED_DT,
        rust_steps_per_java_tick: RUST_STEPS_PER_JAVA_TICK,
        start_y_m: FREE_FALL_START_Y_M,
        rust_mass_kg,
        java_mass_kg: SABLE_STONE_MASS_PER_BLOCK * SABLE_MASS_UNIT_KG,
        samples,
        max_position_error_m,
        rms_position_error_m: (position_square_sum / count).sqrt(),
        max_velocity_error_m_s,
        rms_velocity_error_m_s: (velocity_square_sum / count).sqrt(),
        max_velocity_relative_error,
        drop_m,
        max_position_error_relative_to_drop: max_position_error_m / drop_m,
        position_tolerance_m: FREE_FALL_POSITION_TOLERANCE_M,
        velocity_relative_tolerance: FREE_FALL_VELOCITY_RELATIVE_TOLERANCE,
        rapier_model,
        checks,
    })
}

/// Applies a 98.0 N·s impulse through the platform COM and measures Δv.
pub fn linear_impulse() -> Result<LinearImpulseReport, TestkitError> {
    let mut world = java_world();
    let body = spawn_stone_platform(&mut world, DVec3::ZERO)?;
    let properties = world
        .body_mass_properties(body)
        .ok_or(TestkitError::Invariant("platform has no mass properties"))?;
    let before = world
        .state(body)
        .ok_or(TestkitError::Invariant("platform lost its state"))?
        .linear_velocity;

    // The contract has no impulse entry point: a force held for one fixed step
    // is the equivalent, and gravity is orthogonal to +X so it cannot leak in.
    world.apply_force(
        body,
        DVec3::new(LINEAR_IMPULSE_N_S / crate::FIXED_DT, 0.0, 0.0),
    );
    let advanced = world.advance(crate::FIXED_DT);
    if advanced != 1 {
        return Err(TestkitError::Invariant(
            "impulse advance did not run exactly one step",
        ));
    }
    let after = world
        .state(body)
        .ok_or(TestkitError::Invariant(
            "platform lost its state after the impulse",
        ))?
        .linear_velocity;
    let delta_v = after.x - before.x;

    let relative_error =
        (delta_v - LINEAR_IMPULSE_JAVA_DELTA_V_M_S).abs() / LINEAR_IMPULSE_JAVA_DELTA_V_M_S.abs();
    let damping_factor_per_tick = 1.0 / (1.0 + SABLE_LINEAR_DAMPING_PER_S * crate::FIXED_DT);
    let expected_without_damping_m_s = LINEAR_IMPULSE_N_S / properties.mass;
    // Implicit (Rapier) damping is applied inside the same step, after the
    // force, so it shrinks the new velocity. Explicit damping runs before the
    // step, so the velocity created by this tick's impulse is not damped until
    // the next tick.
    let damping_applied_to_impulse = !JAVA_INTEGRATION.explicit_damping;
    let expected_delta_v_m_s = if damping_applied_to_impulse {
        expected_without_damping_m_s * damping_factor_per_tick
    } else {
        expected_without_damping_m_s
    };
    let mass_relative_error =
        (properties.mass - STONE_PLATFORM_MASS_KG).abs() / STONE_PLATFORM_MASS_KG;

    let checks = vec![
        Check::new(
            "linear_impulse_delta_v_relative",
            relative_error,
            CheckOp::Lt,
            LINEAR_IMPULSE_RELATIVE_TOLERANCE,
        ),
        Check::new(
            "linear_impulse_mass_relative",
            mass_relative_error,
            CheckOp::Lt,
            MASS_RELATIVE_TOLERANCE,
        ),
    ];

    Ok(LinearImpulseReport {
        block_count: STONE_PLATFORM_BLOCK_COUNT,
        mass_kg: properties.mass,
        mass_units: STONE_PLATFORM_MASS_UNITS,
        impulse_n_s: LINEAR_IMPULSE_N_S,
        java_delta_v_m_s: LINEAR_IMPULSE_JAVA_DELTA_V_M_S,
        measured_delta_v_m_s: delta_v,
        relative_error,
        expected_without_damping_m_s,
        damping_factor_per_tick,
        damping_applied_to_impulse,
        expected_delta_v_m_s,
        tolerance_relative: LINEAR_IMPULSE_RELATIVE_TOLERANCE,
        note: if damping_applied_to_impulse {
            "Java applies the impulse instantaneously (Rapier apply_impulse) and reads 1.000 m/s. The contract exposes only one-shot forces, so the replay holds J/dt for one step. Rapier damps the new velocity once with 1/(1+d*dt) = 0.998509, which explains the measured 0.99851 m/s exactly.".to_owned()
        } else {
            "Java applies the impulse instantaneously (Rapier apply_impulse) and reads 1.000 m/s. The contract exposes only one-shot forces, so the replay holds J/dt for one step. Under the explicit profile the damping pass runs before the step, so this tick's impulse is undamped and the measured delta-v is J/m; that matches Java better than the implicit default.".to_owned()
        },
        checks,
    })
}

/// Compares the platform's mass, COM and inertia with the cube + Huygens model,
/// and the oracle's asymmetric four-block COM with its measured value.
pub fn inertia_and_com() -> Result<InertiaReport, TestkitError> {
    let mut world = java_world();
    let body = spawn_stone_platform(&mut world, DVec3::ZERO)?;
    let properties = world
        .body_mass_properties(body)
        .ok_or(TestkitError::Invariant("platform has no mass properties"))?;
    let inertia = properties.inertia_about_com();
    // The platform is a flat 7×7×1 slab: every block is a 1 m cube of 2.0 kg.
    // About the COM the tensor is diagonal by symmetry; off-diagonal terms are
    // f32 noise and are not part of the Java measurement either.
    let measured = [inertia.x_axis.x, inertia.y_axis.y, inertia.z_axis.z];
    let expected = [
        JAVA_INERTIA_X_KG_M2,
        JAVA_INERTIA_Y_KG_M2,
        JAVA_INERTIA_Z_KG_M2,
    ];
    let relative = [
        (measured[0] - expected[0]).abs() / expected[0],
        (measured[1] - expected[1]).abs() / expected[1],
        (measured[2] - expected[2]).abs() / expected[2],
    ];
    let max_inertia_relative_error = relative[0].max(relative[1]).max(relative[2]);

    let com_expected_local_m = DVec3::new(
        STONE_PLATFORM_SIDE_BLOCKS as f64 * 0.5,
        0.5,
        STONE_PLATFORM_SIDE_BLOCKS as f64 * 0.5,
    );
    let com_error_m = (properties.centre_of_mass - com_expected_local_m).length();
    let mass_relative_error =
        (properties.mass - STONE_PLATFORM_MASS_KG).abs() / STONE_PLATFORM_MASS_KG;

    // The oracle's measured COM geometry: 3 blocks in a row plus 1 above an end.
    let mut asymmetric_world = java_world();
    let asymmetric = asymmetric_world.spawn_body(stone_body_desc(
        JAVA_COM_ORIGIN,
        &JAVA_COM_BLOCKS,
        JAVA_COM_ORIGIN.as_dvec3(),
    ))?;
    let asymmetric_mass_kg = asymmetric_world
        .body_mass_properties(asymmetric)
        .map_or(f64::NAN, |properties| properties.mass);
    let asymmetric_com_world = asymmetric_world
        .centre_of_mass(asymmetric)
        .ok_or(TestkitError::Invariant("asymmetric body has no COM"))?;
    let java_com = DVec3::new(
        JAVA_COM_WORLD_M[0],
        JAVA_COM_WORLD_M[1],
        JAVA_COM_WORLD_M[2],
    );
    let asymmetric_com_error_m = (asymmetric_com_world - java_com).length();

    let checks = vec![
        Check::new(
            "inertia_tensor_relative_max",
            max_inertia_relative_error,
            CheckOp::Lt,
            INERTIA_RELATIVE_TOLERANCE,
        ),
        Check::new(
            "inertia_mass_relative",
            mass_relative_error,
            CheckOp::Lt,
            MASS_RELATIVE_TOLERANCE,
        ),
        Check::new(
            "inertia_com_platform",
            com_error_m,
            CheckOp::Lt,
            COM_TOLERANCE_M,
        ),
        Check::new(
            "inertia_com_asymmetric",
            asymmetric_com_error_m,
            CheckOp::Lt,
            COM_TOLERANCE_M,
        ),
    ];

    Ok(InertiaReport {
        block_count: STONE_PLATFORM_BLOCK_COUNT,
        mass_kg: properties.mass,
        mass_expected_kg: STONE_PLATFORM_MASS_KG,
        mass_relative_error,
        com_local_m: properties.centre_of_mass.to_array(),
        com_expected_local_m: com_expected_local_m.to_array(),
        com_error_m,
        inertia_kg_m2: measured,
        inertia_mass_units_block2: [
            measured[0] / SABLE_MASS_UNIT_KG,
            measured[1] / SABLE_MASS_UNIT_KG,
            measured[2] / SABLE_MASS_UNIT_KG,
        ],
        inertia_expected_kg_m2: expected,
        inertia_expected_mass_units_block2: [
            expected[0] / SABLE_MASS_UNIT_KG,
            expected[1] / SABLE_MASS_UNIT_KG,
            expected[2] / SABLE_MASS_UNIT_KG,
        ],
        inertia_relative_errors: relative,
        max_inertia_relative_error,
        asymmetric_mass_kg,
        asymmetric_com_world_m: asymmetric_com_world.to_array(),
        asymmetric_com_java_world_m: JAVA_COM_WORLD_M,
        asymmetric_com_error_m,
        mass_tolerance_relative: MASS_RELATIVE_TOLERANCE,
        com_tolerance_m: COM_TOLERANCE_M,
        inertia_tolerance_relative: INERTIA_RELATIVE_TOLERANCE,
        checks,
    })
}

/// Rest on a static ground whose top face is y = −59, sampled at ticks 20 and
/// 600.
pub fn rest_on_terrain() -> Result<RestReport, TestkitError> {
    let mut world = java_world();
    let half = REST_TERRAIN_SIDE_BLOCKS / 2;
    let mut terrain =
        Vec::with_capacity((REST_TERRAIN_SIDE_BLOCKS * REST_TERRAIN_SIDE_BLOCKS) as usize);
    for x in -half..=half {
        for z in -half..=half {
            terrain.push(IVec3::new(x, REST_TERRAIN_BLOCK_Y, z));
        }
    }
    world.add_static_blocks(terrain);

    // Blocks at y = −59 occupy [−59, −58]; with the body translation at
    // y = −59 the platform is flush on the −59 top face and its COM is −58.5.
    let body = spawn_stone_platform(
        &mut world,
        DVec3::new(0.0, REST_PLATFORM_BLOCK_Y as f64, 0.0),
    )?;

    let mut settled: Option<RestSampleReport> = None;
    let mut after_600: Option<RestSampleReport> = None;
    let mut settled_com = DVec3::ZERO;
    let mut after_600_com = DVec3::ZERO;
    let mut non_finite_observations = 0usize;

    for step in 1..=REST_TOTAL_STEPS {
        let advanced = world.advance(crate::FIXED_DT);
        if advanced != 1 {
            return Err(TestkitError::Invariant(
                "rest advance did not run exactly one step",
            ));
        }
        let state = world
            .state(body)
            .ok_or(TestkitError::Invariant("rest body lost its state"))?;
        let com = world
            .centre_of_mass(body)
            .ok_or(TestkitError::Invariant("rest body lost its COM"))?;
        if !state_is_finite(&state) || !com.is_finite() {
            // Record the sample anyway: the NaN reaches the report and fails the
            // checks, which is more useful than aborting the run.
            non_finite_observations += 1;
        }
        if step == REST_SETTLE_STEPS {
            settled_com = com;
            settled = Some(RestSampleReport {
                rust_step: step,
                java_tick: REST_SETTLE_TICKS,
                t_s: world.time(),
                y_m: com.y,
                vertical_velocity_m_s: state.linear_velocity.y,
                asleep: state.asleep,
            });
        }
        if step == REST_TOTAL_STEPS {
            after_600_com = com;
            after_600 = Some(RestSampleReport {
                rust_step: step,
                java_tick: REST_TOTAL_TICKS,
                t_s: world.time(),
                y_m: com.y,
                vertical_velocity_m_s: state.linear_velocity.y,
                asleep: state.asleep,
            });
        }
    }

    let settled = settled.ok_or(TestkitError::Invariant("rest missed the 20-tick sample"))?;
    let after_600 = after_600.ok_or(TestkitError::Invariant("rest missed the 600-tick sample"))?;
    let penetration_m = (REST_PLATFORM_FLUSH_COM_Y_M - settled.y_m).max(0.0);
    let penetration_delta_m = (penetration_m - JAVA_REST_PENETRATION_M).abs();
    let position_error_settled_m = (settled.y_m - JAVA_REST_SETTLED_Y_M).abs();
    let position_error_600_ticks_m = (after_600.y_m - JAVA_REST_AFTER_600_Y_M).abs();
    let drift_600_ticks_m = (after_600_com - settled_com).length();

    let checks = vec![
        Check::new(
            "rest_position_settled_vs_java",
            position_error_settled_m,
            CheckOp::Lt,
            REST_POSITION_TOLERANCE_M,
        ),
        Check::new(
            "rest_position_600_ticks_vs_java",
            position_error_600_ticks_m,
            CheckOp::Lt,
            REST_POSITION_TOLERANCE_M,
        ),
        Check::new(
            "rest_penetration_delta",
            penetration_delta_m,
            CheckOp::Lt,
            REST_POSITION_TOLERANCE_M,
        ),
        Check::new(
            "rest_drift_600_ticks",
            drift_600_ticks_m,
            CheckOp::Lt,
            REST_DRIFT_TOLERANCE_M,
        ),
        Check::new(
            "rest_non_finite_observations",
            non_finite_observations as f64,
            CheckOp::Le,
            0.0,
        ),
    ];

    Ok(RestReport {
        terrain_surface_y_m: REST_TERRAIN_SURFACE_Y_M,
        platform_flush_com_y_m: REST_PLATFORM_FLUSH_COM_Y_M,
        settled,
        after_600_ticks: after_600,
        java_settled_y_m: JAVA_REST_SETTLED_Y_M,
        java_after_600_ticks_y_m: JAVA_REST_AFTER_600_Y_M,
        penetration_m,
        java_penetration_m: JAVA_REST_PENETRATION_M,
        penetration_delta_m,
        position_error_settled_m,
        position_error_600_ticks_m,
        drift_600_ticks_m,
        java_drift_600_ticks_m: JAVA_REST_DRIFT_M,
        non_finite_observations,
        position_tolerance_m: REST_POSITION_TOLERANCE_M,
        drift_tolerance_m: REST_DRIFT_TOLERANCE_M,
        checks,
    })
}

/// Builds the whole report, including the residual accounting and the verdict.
pub fn build_report() -> Result<JavaParityReport, TestkitError> {
    let free_fall = free_fall()?;
    let linear_impulse = linear_impulse()?;
    let inertia = inertia_and_com()?;
    let rest = rest_on_terrain()?;

    let mut checks = Vec::new();
    checks.extend(free_fall.checks.iter().cloned());
    checks.extend(free_fall.rapier_model.checks.iter().cloned());
    checks.extend(linear_impulse.checks.iter().cloned());
    checks.extend(inertia.checks.iter().cloned());
    checks.extend(rest.checks.iter().cloned());
    let verdict = Verdict::from_checks(&checks);

    let position_check = checks
        .iter()
        .find(|check| check.name == "free_fall_position_max")
        .ok_or(TestkitError::Invariant("missing free-fall position check"))?;
    let velocity_check = checks
        .iter()
        .find(|check| check.name == "free_fall_velocity_relative_max")
        .ok_or(TestkitError::Invariant("missing free-fall velocity check"))?;

    // Both bodies start at rest at t = 0, so the first trapezoid starts at 0.
    let mut velocity_bias_integral_m = 0.0;
    let mut previous_t = 0.0;
    let mut previous_delta_v = 0.0;
    for sample in &free_fall.samples {
        velocity_bias_integral_m +=
            0.5 * (previous_delta_v + sample.velocity_error_m_s) * (sample.t_s - previous_t);
        previous_t = sample.t_s;
        previous_delta_v = sample.velocity_error_m_s;
    }

    let baseline = free_fall
        .integration
        .substep_sweep
        .first()
        .ok_or(TestkitError::Invariant(
            "missing integration sweep baseline",
        ))?;
    let sweep_position_mm = |substeps: u32| {
        free_fall
            .integration
            .substep_sweep
            .iter()
            .find(|row| row.explicit_damping && row.substeps == substeps)
            .map(|row| row.max_position_error_m * 1000.0)
            .unwrap_or(f64::NAN)
    };
    let residual = ResidualReport {
        position_error_m: free_fall.max_position_error_m,
        position_error_relative_to_drop: free_fall.max_position_error_relative_to_drop,
        default_profile_position_error_m: baseline.max_position_error_m,
        position_error_delta_vs_default_m: free_fall.max_position_error_m
            - baseline.max_position_error_m,
        velocity_bias_integral_m,
        position_error_after_velocity_bias_m: free_fall.max_position_error_m
            - velocity_bias_integral_m,
        position_tolerance_m: FREE_FALL_POSITION_TOLERANCE_M,
        position_check_passed: position_check.passed,
        velocity_relative_error: free_fall.max_velocity_relative_error,
        default_profile_velocity_relative_error: baseline.max_velocity_relative_error,
        velocity_relative_tolerance: FREE_FALL_VELOCITY_RELATIVE_TOLERANCE,
        velocity_check_passed: velocity_check.passed,
        explained_causes: vec![
            format!(
                "The opt-in profile (substeps = {}, explicit damping = {}) applies Java's recurrence v' = v(1 - d*dt) + g*dt once per 60 Hz tick and sets Rapier damping to 0. That halves the velocity residual: {:.4} % max instead of {:.4} %, and the impulse now measures J/m to {:.1e} relative.",
                free_fall.integration.substeps,
                free_fall.integration.explicit_damping,
                100.0 * free_fall.max_velocity_relative_error,
                100.0 * baseline.max_velocity_relative_error,
                linear_impulse.relative_error
            ),
            format!(
                "The remaining velocity gap is the tick rate itself: Java damps 20 times a second, the profile 60 times. The recurrence is identical, the discretisation is not, which leaves {:.4} m/s after 2.45 s.",
                free_fall.max_velocity_error_m_s
            ),
            format!(
                "The position residual does not improve: {:.2} mm against {:.2} mm for the default. Java's samples are not symplectic. A constant position fraction f in y += ((1-f)v_prev + f v_curr)dt fits the 25 samples to 15 mm at f = 0.58, while Rapier integrates symplectically (f = 1) and converges to the continuous solution as the substep shrinks. Java sits below that solution, so every extra substep moves away from it: the measured sweep is {:.2} mm at 1 substep, {:.2} mm at 4, {:.2} mm at 8.",
                free_fall.max_position_error_m * 1000.0,
                baseline.max_position_error_m * 1000.0,
                sweep_position_mm(1),
                sweep_position_mm(4),
                sweep_position_mm(8),
            ),
            "Rapier's 4 internal solver substeps are unchanged; the pure f64 recurrence of the installed scheme reproduces the shipped samples to f32 quantization (see free_fall.rapier_model), so the Rust side is fully understood.".to_owned(),
            "f32 at y = 3000 m has a 0.24 mm ULP; it is below the 5 mm tolerance and cannot explain the residual. No contact solver runs in free fall.".to_owned(),
        ],
        unexplained: vec![
            "The exact Java position rule. The f = 0.58 fit leaves 15 mm unexplained, and the exact order of the position update relative to damping and to the /sable info query is not observable.".to_owned(),
            "None at the level of our own trajectory: the f64 recurrence of the installed scheme matches the SableWorld samples within 0.4 mm and 7.7e-5 m/s.".to_owned(),
        ],
        proposed_fix: vec![
            "Absolute position parity needs a different position rule, not more substeps: a trapezoidal/midpoint update (f = 0.5) or an exact replay of the Java tick. Both are outside the two-knob IntegrationProfile and must not be introduced by relaxing the 5 mm check.".to_owned(),
            "Keep the 5 mm check failed as measured; the defensible statement is relative: 0.38 % of a 30.76 m drop, and 0.147 % in velocity.".to_owned(),
        ],
    };

    Ok(JavaParityReport {
        schema: SCHEMA_VERSION,
        scenario: "java_parity".to_owned(),
        source: JavaOracleSource {
            oracle_file: JAVA_ORACLE_FILE.to_owned(),
            captured_utc: JAVA_ORACLE_CAPTURED_UTC.to_owned(),
            sable_version: JAVA_SABLE_VERSION.to_owned(),
            sable_jar_sha256_prefix: JAVA_SABLE_JAR_SHA256_PREFIX.to_owned(),
            notes: vec![
                "Measured on a real Sable 2.0.3 server (CT 153), not synthesised.".to_owned(),
                "Mass uses a numeric game-unit convention: 1 Sable mass unit = 1.0 kg numerically. The runtime measures only J/dv, so only the ratios (stone 2.0, iron 4.0, ...) are proven; the absolute physical unit is not. Under this scale stone is 2.0 kg/m3 and the 7x7x1 platform is 98.0 kg.".to_owned(),
                format!(
                    "Terminal velocity g/d = {SABLE_TERMINAL_VELOCITY_M_S} m/s; the long run reached 101.57 m/s after 17.35 s."
                ),
            ],
        },
        profiles: vec![
            ProfileReport {
                name: "sable_2_0_3_java_runtime".to_owned(),
                gravity_m_s2: SABLE_GRAVITY_M_S2,
                linear_damping_per_s: SABLE_LINEAR_DAMPING_PER_S,
                stone_mass_per_block_units: SABLE_STONE_MASS_PER_BLOCK,
                stone_density_kg_m3: SABLE_STONE_DENSITY_KG_M3,
                note: "Measured by the Java oracle; used by this scenario only.".to_owned(),
            },
            ProfileReport {
                name: "mc_like_engine_default".to_owned(),
                gravity_m_s2: crate::TEST_GRAVITY.length(),
                linear_damping_per_s: 0.0,
                stone_mass_per_block_units: sable_core::DEFAULT_DENSITY,
                stone_density_kg_m3: sable_core::DEFAULT_DENSITY,
                note: "Unchanged default profile of the hovercraft and rover scenarios: contract gravity 32 m/s^2 and 1 000 kg/m^3 per full block, i.e. 1 000 numeric units per block (the Sable mass unit does not apply to this profile).".to_owned(),
            },
        ],
        free_fall,
        linear_impulse,
        inertia,
        rest,
        residual,
        checks,
        verdict,
    })
}

/// Builds the report and writes it to `reports/testkit/java-parity.json`.
pub fn write_report() -> Result<std::path::PathBuf, TestkitError> {
    let report = build_report()?;
    crate::report::write_json(REPORT_FILE, &report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_tick_is_three_rust_steps() {
        assert!((JAVA_TICK_S - crate::FIXED_DT * RUST_STEPS_PER_JAVA_TICK as f64).abs() < 1e-12);
    }

    #[test]
    fn platform_mass_follows_from_the_mass_table() {
        assert!(
            (STONE_PLATFORM_MASS_UNITS
                - STONE_PLATFORM_BLOCK_COUNT as f64 * SABLE_STONE_MASS_PER_BLOCK)
                .abs()
                < 1e-12
        );
        assert!(
            (STONE_PLATFORM_MASS_KG - STONE_PLATFORM_MASS_UNITS * SABLE_MASS_UNIT_KG).abs() < 1e-9
        );
    }

    #[test]
    fn inertia_prediction_matches_the_cube_huygens_model() {
        // m/12*(a^2+b^2) + Huygens, m = 2.0 kg/block, 7x7x1. The constants are
        // rounded to 1e-3 kg·m², inside Rapier's f32 resolution.
        let analytic_x = 408.333_333_333_333_3;
        let analytic_y = 800.333_333_333_333_3;
        assert!((JAVA_INERTIA_X_KG_M2 - analytic_x).abs() < 0.01);
        assert!((JAVA_INERTIA_Y_KG_M2 - analytic_y).abs() < 0.01);
        assert!((JAVA_INERTIA_Z_KG_M2 - analytic_x).abs() < 0.01);
        assert!((JAVA_INERTIA_X_KG_M2 - JAVA_INERTIA_Z_KG_M2).abs() < 0.01);
    }
}
