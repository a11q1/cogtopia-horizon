//! Six-group delayed-neutron point kinetics for the reactor controller.
//!
//! The six-group core, the beta/lambda constants and the 20 ms substepping are
//! the ones validated in
//! `upstream/create-horizon/mixins/create/engine/src/core/going_nuclear.rs`, the
//! original Rust core of the Going Nuclear 0.512-8 port. That module keeps the
//! game-independent `PointKinetics` state; this module adds the reactor-level
//! state the block entity persists (fuel, rod insertion, temperature, simulated
//! time and the three documented parameter sets) and exposes one deterministic
//! server-tick entry point.
//!
//! Everything is `f64`, single-threaded and deterministic. There is no RNG, no
//! clock source and no panic path: a non-finite intermediate is clamped back
//! into range, and a stored state that cannot be represented is refused by the
//! NBT codec rather than silently repaired.
//!
//! # Model
//!
//! The state is the original seven-value point-kinetics snapshot (six
//! precursors then power) plus fuel, rod insertion, time and the P2
//! [`Thermal`] stage (temperature, steam, pressure, coolant, heat rate and
//! efficiency). One server tick is 50 ms; the reactor clock advances in fixed
//! 20 ms substeps, so a tick performs two or three substeps (2.5 on average).
//! The neutronics part of the substep is the original exponential-source
//! integration:
//!
//! ```text
//! a  = beta / generation_time * (rho_dollars - 1)
//! q  = beta / generation_time * (sum(precursors) + source)
//! n1 = level + (n - level) * exp(a * h),  level = -q / a
//! Cg = Cg * exp(-lambda_g * h) + fraction_g * mean * (1 - exp(-lambda_g * h))
//! ```
//!
//! Reactivity is expressed in dollars, exactly as the original core expects:
//!
//! ```text
//! rho_dollars = base + fuel_worth * fuel
//!             - rod_worth * control_rod
//!             + temperature_coefficient * max(0, temperature - ambient)
//! ```
//!
//! `control_rod` is `0` when withdrawn and `1` when fully inserted, so
//! inserting the rods always subtracts reactivity. Fuel is a `0..=1` fraction;
//! the base is negative, so a controller with no fuel is subcritical even with
//! the rods withdrawn. The startup source is only applied while fuel remains,
//! so a fuelled reactor can start from zero flux and an empty one decays.
//!
//! # Parameter sets
//!
//! | Parameter | `SIMPLE` | `REALISTIC` | `CHAOS` |
//! | --- | ---: | ---: | ---: |
//! | base reactivity (dollars) | -0.10 | -0.20 | -0.50 |
//! | fuel worth at full load (dollars) | 0.20 | 0.40 | 1.00 |
//! | rod worth fully inserted (dollars) | 1.00 | 2.00 | 3.00 |
//! | temperature coefficient (dollars/K) | 0.0 | -5e-5 | 0.0 |
//! | startup source (flux units) | 1e-7 | 1e-7 | 1e-6 |
//! | thermal stage | shared P2 conductance, see `thermal.rs` | same | same |
//! | burn (fuel/s per flux unit) | 1e-7 | 2e-7 | 1e-6 |
//! | flux cap | 10_000 | 100_000 | 1_000_000 |
//!
//! `SIMPLE` is the forgiving laboratory set: fresh fuel and withdrawn rods give
//! `+0.10` dollars, full insertion `-0.90` dollars, no temperature feedback.
//! `REALISTIC` doubles the fuel and rod worth and adds a small negative
//! temperature feedback. `CHAOS` is deliberately unstable: fresh fuel and
//! withdrawn rods give `+0.50` dollars, cooling is weak and burn is fast. None
//! of the sets uses randomness; "chaos" is an amplification of the deterministic
//! parameters, not a random perturbation.
//!
//! Flux is a normalized power display value (`0..=1_000_000`), not a claim of
//! neutrons per square centimetre per second. Temperature is degrees Celsius,
//! time is simulated seconds.
//!
//! # Thermal stage
//!
//! After the neutronics update of every substep, [`Thermal::step`] derives the
//! thermal power from the new flux and fuel, cools the core through the coolant
//! and control-rod conductance, turns heat above boiling into stored steam,
//! derives pressure from steam and temperature, opens a relief valve above
//! 60 bar and computes an efficiency value. Insufficient coolant raises the
//! temperature and lowers the efficiency; excess coolant lowers both the
//! temperature and the steam. The temperature is the same value the reactivity
//! uses, so the feedback loop remains closed. The stage is documented in
//! `thermal.rs`; it creates no fluid, turbine, radiation or multiblock.
//!
//! # Turbine and electric stage
//!
//! After the thermal update of every substep, [`Turbine::step`] derives a steam
//! admission and a no-load speed target from the stored pressure and steam,
//! integrates the shaft speed with a first-order lag, and computes shaft and
//! electric power. The turbine is numeric only: it does not create a Create
//! rotation, a Power Grid connection, a fluid or a second block. It draws
//! stored steam only in proportion to the commanded load, so the default P3
//! migration (`load = 0`) leaves the P2 steam behaviour unchanged. The model is
//! documented in `turbine.rs`.

use std::fmt;

use crate::thermal::Thermal;
use crate::turbine::Turbine;

/// Delayed-neutron groups.
pub const DELAYED_GROUPS: usize = 6;
/// Fixed integration step. A server tick advances two or three of these.
pub const SUB_STEP_SECONDS: f64 = 0.02;
/// One server tick of reactor time.
pub const TICK_SECONDS: f64 = 0.05;
/// Upper bound for `neutron_flux`, matching the NBT codec.
pub const MAX_FLUX: f64 = 1_000_000.0;
/// Upper bound for `temperature`, in degrees Celsius, matching the NBT codec.
pub const MAX_TEMPERATURE: f64 = 5_000.0;
/// Ambient temperature; cooling pulls the reactor back to this value.
pub const AMBIENT_TEMPERATURE: f64 = 20.0;
/// Upper bound for persisted simulated time (about 31,700 years).
pub const MAX_TIME: f64 = 1.0e12;
/// Hard ceiling for one manual `advance_substeps` call, so a malformed lab
/// command cannot spin forever.
#[allow(dead_code)] // used by the test and lab entry point, not by the tick
pub const MAX_SUBSTEPS: u32 = 1_000_000;

/// Going Nuclear 0.512-8 `PlantConfig` delayed-neutron fractions.
pub const BETA: [f64; DELAYED_GROUPS] =
    [2.15e-4, 0.001_424, 0.001_274, 0.002_568, 7.48e-4, 2.73e-4];
/// Going Nuclear 0.512-8 `PlantConfig` decay constants, in inverse seconds.
pub const LAMBDA: [f64; DELAYED_GROUPS] = [0.0124, 0.0305, 0.111, 0.301, 1.14, 3.01];
/// Going Nuclear 0.512-8 `PlantConfig` neutron generation time, in seconds.
pub const GENERATION_TIME: f64 = 2.0e-5;

const BETA_TOTAL: f64 = BETA[0] + BETA[1] + BETA[2] + BETA[3] + BETA[4] + BETA[5];
const FRACTIONS: [f64; DELAYED_GROUPS] = [
    BETA[0] / BETA_TOTAL,
    BETA[1] / BETA_TOTAL,
    BETA[2] / BETA_TOTAL,
    BETA[3] / BETA_TOTAL,
    BETA[4] / BETA_TOTAL,
    BETA[5] / BETA_TOTAL,
];

/// The physics style stored in `mode`. The NBT spelling is the canonical
/// uppercase form; the command accepts either case and canonicalises it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Simple,
    Realistic,
    Chaos,
}

impl Mode {
    /// The canonical NBT spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Simple => "SIMPLE",
            Self::Realistic => "REALISTIC",
            Self::Chaos => "CHAOS",
        }
    }

    /// Strict decode for saved NBT: only the canonical uppercase spelling.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "SIMPLE" => Ok(Self::Simple),
            "REALISTIC" => Ok(Self::Realistic),
            "CHAOS" => Ok(Self::Chaos),
            other => Err(format!(
                "unknown mode {other:?}; expected SIMPLE, REALISTIC or CHAOS"
            )),
        }
    }

    /// The documented parameter set for this mode.
    pub fn params(self) -> Params {
        match self {
            Self::Simple => Params {
                base_dollars: -0.10,
                fuel_dollars: 0.20,
                rod_dollars: 1.00,
                temperature_dollars_per_kelvin: 0.0,
                source: 1.0e-7,
                burn_per_flux_second: 1.0e-7,
                flux_cap: 10_000.0,
            },
            Self::Realistic => Params {
                base_dollars: -0.20,
                fuel_dollars: 0.40,
                rod_dollars: 2.00,
                temperature_dollars_per_kelvin: -5.0e-5,
                source: 1.0e-7,
                burn_per_flux_second: 2.0e-7,
                flux_cap: 100_000.0,
            },
            Self::Chaos => Params {
                base_dollars: -0.50,
                fuel_dollars: 1.00,
                rod_dollars: 3.00,
                temperature_dollars_per_kelvin: 0.0,
                source: 1.0e-6,
                burn_per_flux_second: 1.0e-6,
                flux_cap: MAX_FLUX,
            },
        }
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(self.as_str())
    }
}

/// One documented parameter set. Values are copied into a `Kinetics` step, so
/// a later `Mode` change takes effect on the next substep without touching the
/// stored state.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// Reactivity with no fuel and the rods withdrawn, in dollars.
    pub base_dollars: f64,
    /// Reactivity added by a full fuel load, in dollars.
    pub fuel_dollars: f64,
    /// Reactivity removed by fully inserting the rods, in dollars.
    pub rod_dollars: f64,
    /// Negative temperature feedback, in dollars per kelvin above ambient.
    pub temperature_dollars_per_kelvin: f64,
    /// Startup neutron source, in flux units; zero when the fuel is empty.
    pub source: f64,
    /// Fuel burned, in fuel fraction per second per flux unit.
    pub burn_per_flux_second: f64,
    /// Hard flux cap for this mode.
    pub flux_cap: f64,
}

/// The complete persisted reactor state advanced by the block entity tick.
#[derive(Clone, Debug, PartialEq)]
pub struct Kinetics {
    /// Normalized neutron flux / power, `0..=MAX_FLUX`.
    pub neutron_flux: f64,
    /// The six delayed-neutron precursor groups, in `BETA` order.
    pub precursors: [f64; DELAYED_GROUPS],
    /// Fuel fraction, `0..=1`.
    pub fuel: f64,
    /// Rod insertion, `0` withdrawn and `1` fully inserted.
    pub control_rod: f64,
    /// Simulated reactor time in seconds, `0..=MAX_TIME`.
    pub time: f64,
    /// The active parameter set.
    pub mode: Mode,
    /// Temperature, steam, pressure, coolant, heat rate and efficiency.
    pub thermal: Thermal,
    /// Shaft speed, shaft/electric power, load and turbine efficiency.
    pub turbine: Turbine,
}

impl Kinetics {
    /// A fresh controller: full fuel, rods fully inserted, no flux, ambient
    /// temperature, no steam and no elapsed time. This is the P0 marker state.
    pub fn fresh(mode: Mode) -> Self {
        Self {
            neutron_flux: 0.0,
            precursors: [0.0; DELAYED_GROUPS],
            fuel: 1.0,
            control_rod: 1.0,
            time: 0.0,
            mode,
            thermal: Thermal::fresh(),
            turbine: Turbine::fresh(),
        }
    }

    /// The precursor vector at equilibrium for `flux`. Used by the v1 → v2
    /// migration and by `set` when the commanded flux changes, so a restored
    /// or newly set power does not start with a stale precursor vector.
    pub fn equilibrium_precursors(flux: f64) -> [f64; DELAYED_GROUPS] {
        let flux = clamp_finite(flux, 0.0, MAX_FLUX);
        FRACTIONS.map(|fraction| fraction * flux)
    }

    /// Set the flux and seed the six precursors at equilibrium. Temperature,
    /// fuel, rod insertion and time are untouched.
    #[allow(dead_code)] // test/lab helper; the command seeds through equilibrium_precursors
    pub fn seed_equilibrium(&mut self, flux: f64) {
        self.neutron_flux = clamp_finite(flux, 0.0, MAX_FLUX);
        self.precursors = Self::equilibrium_precursors(self.neutron_flux);
    }

    /// Change the parameter set without touching any state value. This is the
    /// "mode switch does not reset the state" contract.
    #[allow(dead_code)] // the mode-only edit path lives in the command tests
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    /// Validate every stored value and normalise negative zero. The command
    /// path calls this before any world write; the NBT decoder calls it before
    /// returning a payload.
    pub fn validated(mut self) -> Result<Self, String> {
        check_range("neutron_flux", self.neutron_flux, 0.0, MAX_FLUX)?;
        for (index, value) in self.precursors.iter().enumerate() {
            check_range(&format!("precursors[{index}]"), *value, 0.0, MAX_FLUX)?;
        }
        check_range("fuel", self.fuel, 0.0, 1.0)?;
        check_range("control_rod", self.control_rod, 0.0, 1.0)?;
        check_range("time", self.time, 0.0, MAX_TIME)?;
        self.thermal = self.thermal.validated()?;
        self.turbine = self.turbine.validated()?;

        self.neutron_flux = normalise_zero(self.neutron_flux);
        for value in &mut self.precursors {
            *value = normalise_zero(*value);
        }
        self.fuel = normalise_zero(self.fuel);
        self.control_rod = normalise_zero(self.control_rod);
        self.time = normalise_zero(self.time);
        Ok(self)
    }

    /// Advance one server tick: 50 ms of reactor time in two or three fixed
    /// 20 ms substeps. Returns the substeps actually performed.
    pub fn advance_tick(&mut self) -> u32 {
        let before = self.time;
        let after = (before + TICK_SECONDS).min(MAX_TIME);
        let substeps = substeps_between(before, after);
        self.time = after;
        for _ in 0..substeps {
            self.substep();
        }
        substeps
    }

    /// Advance `ticks` server ticks, returning the substeps performed.
    pub fn advance_ticks(&mut self, ticks: u32) -> u32 {
        let mut total = 0;
        for _ in 0..ticks {
            total += self.advance_tick();
        }
        total
    }

    /// Advance `substeps` fixed 20 ms steps, for tests and the lab command.
    /// The count is clamped to `MAX_SUBSTEPS`; the performed count is returned.
    #[allow(dead_code)] // test/lab entry point; the server tick uses advance_tick
    pub fn advance_substeps(&mut self, substeps: u32) -> u32 {
        let substeps = substeps.min(MAX_SUBSTEPS);
        for _ in 0..substeps {
            self.substep();
        }
        self.time = (self.time + f64::from(substeps) * SUB_STEP_SECONDS).min(MAX_TIME);
        substeps
    }

    /// The reactivity of the current state, in dollars. Bounded so a malformed
    /// stored value cannot produce an infinite exponent.
    pub fn reactivity_dollars(&self, params: Params) -> f64 {
        let fuel = clamp_finite(self.fuel, 0.0, 1.0);
        let rod = clamp_finite(self.control_rod, 0.0, 1.0);
        let feedback = params.temperature_dollars_per_kelvin
            * clamp_finite(
                self.thermal.temperature - AMBIENT_TEMPERATURE,
                0.0,
                MAX_TEMPERATURE,
            );
        clamp_finite(
            params.base_dollars + params.fuel_dollars * fuel - params.rod_dollars * rod + feedback,
            -50.0,
            50.0,
        )
    }

    /// The exact six-group substep from the original core, plus fuel burn and
    /// the P2 thermal/steam stage. Every write is clamped to a finite,
    /// documented range.
    fn substep(&mut self) {
        let params = self.mode.params();
        let rho_dollars = self.reactivity_dollars(params);
        // A reactor with no fuel has no fission source. The stored source is
        // therefore ignored at zero fuel, so the state decays instead of
        // hovering at a source-driven floor.
        let source = if self.fuel > 0.0 { params.source } else { 0.0 };
        let h = SUB_STEP_SECONDS;
        let a = BETA_TOTAL / GENERATION_TIME * (rho_dollars - 1.0);
        let ah = a * h;
        let keep = LAMBDA.map(|lambda| (-lambda * h).exp());
        let precursor_sum = self.precursors.iter().sum::<f64>();
        let q = BETA_TOTAL / GENERATION_TIME * (precursor_sum + source);

        let (next, mean) = if ah.abs() < 1.0e-9 {
            let next = self.neutron_flux + (a * self.neutron_flux + q) * h;
            (next, 0.5 * (self.neutron_flux + next))
        } else {
            let level = -q / a;
            let exponential = ah.min(60.0).exp();
            (
                level + (self.neutron_flux - level) * exponential,
                level + (self.neutron_flux - level) * (exponential - 1.0) / ah,
            )
        };
        let next = clamp_finite(next, 0.0, params.flux_cap);
        let mean = clamp_finite(mean, 0.0, params.flux_cap);

        for group in 0..DELAYED_GROUPS {
            let value = self.precursors[group] * keep[group]
                + FRACTIONS[group] * mean * (1.0 - keep[group]);
            self.precursors[group] = clamp_finite(value, 0.0, MAX_FLUX);
        }
        self.neutron_flux = next;

        // Fuel burn is proportional to the current flux; the rods are a
        // separate, position-only control, not a fuel consumer.
        if self.fuel > 0.0 && self.neutron_flux > 0.0 {
            let burned = params.burn_per_flux_second * self.neutron_flux * h;
            self.fuel = clamp_finite(self.fuel - burned, 0.0, 1.0);
        }

        // P2 thermal stage, after the neutronics update: the heat comes from
        // the new flux and the remaining fuel, then temperature, steam,
        // pressure and efficiency are integrated with the same 20 ms step.
        self.thermal
            .step(self.neutron_flux, self.fuel, self.control_rod, h);

        // P3 turbine stage, after the thermal update: pressure and steam drive
        // the shaft speed, and the commanded load converts shaft power into
        // electric power. It is numeric only and draws steam only when loaded.
        self.turbine.step(&mut self.thermal, h);
    }

    /// A deterministic, JSON-shaped rendering of the full state. Used by the
    /// determinism test and available to a lab command; it is not persisted.
    #[allow(dead_code)] // deterministic test/diagnostic view, not persisted
    pub fn state_json(&self) -> String {
        let precursors = self
            .precursors
            .iter()
            .map(|value| format!("{value:?}"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"flux\":{:?},\"precursors\":[{}],\"fuel\":{:?},\"control_rod\":{:?},\"temperature\":{:?},\"steam\":{:?},\"pressure\":{:?},\"coolant\":{:?},\"heat_rate\":{:?},\"efficiency\":{:?},\"turbine_rpm\":{:?},\"shaft_power_kw\":{:?},\"electric_power_kw\":{:?},\"turbine_load\":{:?},\"turbine_efficiency\":{:?},\"time\":{:?},\"mode\":\"{}\"}}",
            self.neutron_flux,
            precursors,
            self.fuel,
            self.control_rod,
            self.thermal.temperature,
            self.thermal.steam,
            self.thermal.pressure,
            self.thermal.coolant,
            self.thermal.heat_rate,
            self.thermal.efficiency,
            self.turbine.rpm,
            self.turbine.shaft_power_kw,
            self.turbine.electric_power_kw,
            self.turbine.load,
            self.turbine.efficiency,
            self.time,
            self.mode.as_str(),
        )
    }
}

fn substeps_between(before: f64, after: f64) -> u32 {
    if !before.is_finite() || !after.is_finite() || after <= before {
        return 0;
    }
    // The epsilon keeps 0.05 / 0.02 == 2.5 on the intended side despite the
    // binary representation of both values.
    let first = (before / SUB_STEP_SECONDS + 1.0e-9).floor();
    let last = (after / SUB_STEP_SECONDS + 1.0e-9).floor();
    (last - first).clamp(0.0, 3.0) as u32
}

pub(crate) fn clamp_finite(value: f64, min: f64, max: f64) -> f64 {
    if value.is_nan() {
        min
    } else {
        value.clamp(min, max)
    }
}

fn check_range(name: &str, value: f64, min: f64, max: f64) -> Result<(), String> {
    if !value.is_finite() {
        return Err(format!("{name} must be finite"));
    }
    if !(min..=max).contains(&value) {
        return Err(format!(
            "{name} must be between {min} and {max}, got {value}"
        ));
    }
    Ok(())
}

pub(crate) fn normalise_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(mode: Mode, flux: f64, fuel: f64, rod: f64) -> Kinetics {
        let mut kinetics = Kinetics::fresh(mode);
        kinetics.seed_equilibrium(flux);
        kinetics.fuel = fuel;
        kinetics.control_rod = rod;
        kinetics
    }

    #[test]
    fn zero_fuel_decays_flux_without_nan() {
        let mut kinetics = running(Mode::Simple, 1_000.0, 0.0, 0.0);
        let initial = kinetics.neutron_flux;
        kinetics.advance_substeps(10_000);

        assert!(kinetics.neutron_flux < initial * 0.5, "flux did not decay");
        assert!(kinetics.neutron_flux.is_finite());
        assert!(kinetics.thermal.temperature.is_finite());
        assert!(kinetics.precursors.iter().all(|value| value.is_finite()));
        assert!(kinetics.precursors.iter().all(|value| *value >= 0.0));
        assert_eq!(kinetics.fuel, 0.0);
    }

    #[test]
    fn fully_inserted_rods_are_subcritical_and_decay() {
        let mut kinetics = running(Mode::Simple, 1_000.0, 1.0, 1.0);
        let initial = kinetics.neutron_flux;
        kinetics.advance_substeps(1_000);

        assert!(
            kinetics.neutron_flux < initial * 0.5,
            "inserted rods did not produce a subcritical decay: {}",
            kinetics.neutron_flux
        );
        assert!(kinetics.neutron_flux.is_finite());
        assert!(kinetics.thermal.temperature < MAX_TEMPERATURE);
    }

    #[test]
    fn withdrawn_rods_and_fuel_raise_flux_and_temperature_within_bounds() {
        let mut kinetics = running(Mode::Simple, 100.0, 1.0, 0.0);
        let initial_flux = kinetics.neutron_flux;
        let initial_temperature = kinetics.thermal.temperature;
        kinetics.advance_ticks(100);

        assert!(kinetics.neutron_flux > initial_flux, "flux did not rise");
        assert!(
            kinetics.thermal.temperature > initial_temperature,
            "temperature did not rise"
        );
        assert!(kinetics.neutron_flux <= Mode::Simple.params().flux_cap);
        assert!(kinetics.thermal.temperature <= MAX_TEMPERATURE);
        assert!(kinetics.neutron_flux.is_finite());
        assert!(kinetics.thermal.temperature.is_finite());
        assert!(kinetics.fuel < 1.0, "fuel was not burned");
        assert!(kinetics.fuel >= 0.0);
    }

    #[test]
    fn twenty_millisecond_substeps_are_deterministic() {
        let mut first = running(Mode::Realistic, 2_500.0, 1.0, 0.1);
        let mut second = first.clone();
        for _ in 0..73 {
            first.advance_tick();
            second.advance_tick();
        }
        assert_eq!(first.state_json(), second.state_json());
        assert!(first.thermal.steam > 0.0, "steam did not form");
        assert!(first.thermal.heat_rate > 0.0);

        // The JSON is exact, not rounded: two different flux values differ.
        let mut different = first.clone();
        different.neutron_flux += 1.0;
        assert_ne!(first.state_json(), different.state_json());
    }

    #[test]
    fn advance_tick_uses_two_or_three_substeps_per_fifty_ms() {
        let mut kinetics = Kinetics::fresh(Mode::Simple);
        let mut pattern = Vec::new();
        let mut total = 0;
        for _ in 0..100 {
            let substeps = kinetics.advance_tick();
            assert!((2..=3).contains(&substeps));
            pattern.push(substeps);
            total += substeps;
        }
        assert_eq!(total, 250);
        assert!((kinetics.time - 5.0).abs() < 1.0e-9);
        assert!(pattern.contains(&2));
        assert!(pattern.contains(&3));
    }

    #[test]
    fn ten_thousand_substeps_stay_finite() {
        for mode in [Mode::Simple, Mode::Realistic, Mode::Chaos] {
            let mut kinetics = running(mode, 1_000.0, 1.0, 0.3);
            kinetics.advance_substeps(10_000);

            assert!(kinetics.neutron_flux.is_finite(), "{mode:?} flux");
            assert!(
                kinetics.thermal.temperature.is_finite(),
                "{mode:?} temperature"
            );
            assert!(kinetics.thermal.steam.is_finite(), "{mode:?} steam");
            assert!(kinetics.thermal.pressure.is_finite(), "{mode:?} pressure");
            assert!(kinetics.thermal.heat_rate.is_finite(), "{mode:?} heat");
            assert!(
                kinetics.thermal.efficiency.is_finite(),
                "{mode:?} efficiency"
            );
            assert!(kinetics.fuel.is_finite(), "{mode:?} fuel");
            assert!(kinetics.time.is_finite(), "{mode:?} time");
            assert!(kinetics.precursors.iter().all(|value| value.is_finite()));
            assert!((0.0..=mode.params().flux_cap).contains(&kinetics.neutron_flux));
            assert!((0.0..=MAX_TEMPERATURE).contains(&kinetics.thermal.temperature));
            assert!((0.0..=1.0).contains(&kinetics.fuel));
            assert!(kinetics.precursors.iter().all(|value| *value >= 0.0));
            assert!(kinetics.thermal.steam >= 0.0);
            assert!(kinetics.thermal.pressure >= 0.0);
            assert!(kinetics.thermal.efficiency >= 0.0);
        }
    }

    #[test]
    fn mode_switch_keeps_the_state() {
        let mut kinetics = running(Mode::Simple, 321.5, 0.75, 0.4);
        kinetics.advance_ticks(37);
        let before = kinetics.clone();
        let json_before = kinetics.state_json();

        kinetics.set_mode(Mode::Chaos);

        assert_eq!(kinetics.mode, Mode::Chaos);
        assert_eq!(kinetics.neutron_flux, before.neutron_flux);
        assert_eq!(kinetics.precursors, before.precursors);
        assert_eq!(kinetics.fuel, before.fuel);
        assert_eq!(kinetics.control_rod, before.control_rod);
        assert_eq!(kinetics.thermal, before.thermal);
        assert_eq!(kinetics.time, before.time);
        assert_ne!(kinetics.state_json(), json_before);
    }

    #[test]
    fn equilibrium_precursors_are_non_negative_and_bounded() {
        let precursors = Kinetics::equilibrium_precursors(MAX_FLUX);
        let sum = precursors.iter().sum::<f64>();
        assert!((sum - MAX_FLUX).abs() < 1.0e-6);
        assert!(precursors.iter().all(|value| *value >= 0.0));
        assert!(
            Kinetics::equilibrium_precursors(f64::NAN)
                .iter()
                .all(|v| *v == 0.0)
        );
        assert!(
            Kinetics::equilibrium_precursors(-10.0)
                .iter()
                .all(|v| *v == 0.0)
        );
    }
}
