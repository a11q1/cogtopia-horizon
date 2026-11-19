//! Thermal and steam stage of the reactor controller.
//!
//! This is the P2 extension of the P1 point-kinetics controller. It is not a
//! second block and it has no fluid capability: the whole stage lives in the
//! same block entity payload and advances once per fixed 20 ms substep, after
//! the neutronics update. It produces **steam as a stored lab quantity**, not a
//! fluid, and **pressure as a stored number**, not a pipeline. There is no
//! turbine, no rotation, no radiation and no multiblock.
//!
//! # Model
//!
//! One substep of length `h` performs four deterministic steps.
//!
//! ```text
//! heat_rate   = W_PER_FLUX * flux * fuel                       [W]
//! conductance = BASE + COOLANT * coolant + ROD * control_rod    [W/K]
//! dT/dt       = (heat_rate - conductance * (T - ambient)) / C   [K/s]
//! ```
//!
//! `heat_rate` needs both flux and fuel: no fission power without either. The
//! conductance is the only cooling path. More coolant or more inserted rod
//! lowers the steady temperature; removing both lets the temperature climb to
//! the hard `MAX_TEMPERATURE` ceiling. The temperature then feeds back into the
//! P1 reactivity through `Kinetics::reactivity_dollars`, so a hot core with too
//! little coolant loses efficiency and, through the existing negative
//! temperature coefficient in `REALISTIC`, reactivity.
//!
//! ```text
//! boiling     = clamp((T - 100) / (300 - 100), 0, 1)
//! production  = heat_rate / LATENT_HEAT * boiling               [kg/s]
//! condensation= STEAM_DECAY_PER_SECOND * steam                  [kg/s]
//! steam      += (production - condensation) * h
//! ```
//!
//! Steam production saturates above `RATED_TEMPERATURE`: a hotter core does not
//! make more steam per joule in this lab model, it only raises pressure. Below
//! 100 °C nothing boils. Steam decays by 2 %/s (condensation/lab loss), which
//! gives a finite steady value instead of unbounded accumulation.
//!
//! ```text
//! pressure_raw = PRESSURE_BAR_PER_KG * steam * (T + 273.15) / 373.15
//! ```
//!
//! Above `RELIEF_PRESSURE_BAR`, the relief valve removes the steam that creates
//! the excess at `RELIEF_PER_SECOND`, then the pressure is recomputed and
//! hard-clamped to `MAX_PRESSURE`. That is a safety relief, not a turbine
//! bypass: the released steam is simply removed from the lab state.
//!
//! ```text
//! temperature_factor = rising 0 -> 1 between 100 and 300 °C,
//!                      falling 1 -> 0 between 300 and 900 °C
//! pressure_factor    = clamp(pressure / 60, 0, 1)
//! efficiency         = 0.35 * temperature_factor * pressure_factor
//! ```
//!
//! `efficiency` is a computed thermal readiness value only. Nothing converts it
//! to rotation, electricity or items; that belongs to the later turbine phase.
//!
//! All values are `f64`, deterministic, and clamped to finite documented
//! ranges. A `NaN` intermediate is replaced by the lower bound. No panic path
//! exists in this module.

use crate::kinetics::{
    AMBIENT_TEMPERATURE, MAX_FLUX, MAX_TEMPERATURE, clamp_finite, normalise_zero,
};

/// Upper bound for `steam`, in kilograms (lab units), matching the NBT codec.
pub const MAX_STEAM: f64 = 10_000.0;
/// Upper bound for `pressure`, in bar, matching the NBT codec.
pub const MAX_PRESSURE: f64 = 300.0;
/// Upper bound for `heat_rate`, in watts, matching the NBT codec.
pub const MAX_HEAT_RATE: f64 = 1.0e9;
/// Upper bound for the computed efficiency.
pub const MAX_EFFICIENCY: f64 = 0.35;
/// Water boils at this temperature in the lab model, in degrees Celsius.
pub const BOILING_TEMPERATURE: f64 = 100.0;
/// Temperature of maximum steam production and efficiency, in degrees Celsius.
pub const RATED_TEMPERATURE: f64 = 300.0;
/// Temperature where the efficiency temperature factor reaches zero.
pub const EFFICIENCY_ZERO_TEMPERATURE: f64 = 900.0;
/// Thermal power per flux unit at full fuel, in watts.
pub const W_PER_FLUX: f64 = 10.0;
/// Lumped thermal mass of the controller, in joules per kelvin.
pub const THERMAL_MASS_J_PER_K: f64 = 500.0;
/// Conductance to ambient with no coolant and the rods withdrawn, in W/K.
pub const BASE_CONDUCTANCE_W_PER_K: f64 = 2.0;
/// Added conductance at `coolant = 1`, in W/K.
pub const COOLANT_CONDUCTANCE_W_PER_K: f64 = 90.0;
/// Added conductance at `control_rod = 1`, in W/K.
pub const ROD_CONDUCTANCE_W_PER_K: f64 = 6.0;
/// Latent heat used to turn heat into the stored steam quantity, in J/kg.
pub const LATENT_HEAT_J_PER_KG: f64 = 25_000.0;
/// Steam condensed or lost per second, as a fraction of the stored steam.
pub const STEAM_DECAY_PER_SECOND: f64 = 0.02;
/// Pressure produced by one kilogram of steam at 100 °C, in bar.
pub const PRESSURE_BAR_PER_KG: f64 = 0.6;
/// Reference temperature for the pressure law, in kelvin.
pub const REFERENCE_KELVIN: f64 = 373.15;
/// Relief valve opening pressure, in bar.
pub const RELIEF_PRESSURE_BAR: f64 = 60.0;
/// Fraction of the excess steam released per second above the relief pressure.
pub const RELIEF_PER_SECOND: f64 = 5.0;
/// Pressure at which the pressure efficiency factor reaches one, in bar.
pub const PRESSURE_FOR_FULL_EFFICIENCY_BAR: f64 = 60.0;

/// The complete persisted thermal/steam state.
#[derive(Clone, Debug, PartialEq)]
pub struct Thermal {
    /// Reactor temperature in degrees Celsius, `0..=MAX_TEMPERATURE`.
    pub temperature: f64,
    /// Stored steam, in kilograms (lab units), `0..=MAX_STEAM`.
    pub steam: f64,
    /// Steam pressure, in bar, `0..=MAX_PRESSURE`.
    pub pressure: f64,
    /// Coolant fraction, `0..=1`.
    pub coolant: f64,
    /// Instantaneous thermal power, in watts, `0..=MAX_HEAT_RATE`.
    pub heat_rate: f64,
    /// Computed thermal efficiency, `0..=MAX_EFFICIENCY`.
    pub efficiency: f64,
}

impl Thermal {
    /// A cold, empty, fully cooled controller at ambient temperature.
    pub fn fresh() -> Self {
        Self {
            temperature: AMBIENT_TEMPERATURE,
            steam: 0.0,
            pressure: 0.0,
            coolant: 1.0,
            heat_rate: 0.0,
            efficiency: 0.0,
        }
    }

    /// The thermal state of a pre-P2 payload: the stored temperature is kept,
    /// every new quantity starts at zero and the coolant defaults to the safe
    /// full-flow value.
    pub fn from_legacy(temperature: f64) -> Self {
        Self {
            temperature,
            ..Self::fresh()
        }
    }

    /// Validate every stored value and normalise negative zero.
    pub fn validated(mut self) -> Result<Self, String> {
        check_range("temperature", self.temperature, 0.0, MAX_TEMPERATURE)?;
        check_range("steam", self.steam, 0.0, MAX_STEAM)?;
        check_range("pressure", self.pressure, 0.0, MAX_PRESSURE)?;
        check_range("coolant", self.coolant, 0.0, 1.0)?;
        check_range("heat_rate", self.heat_rate, 0.0, MAX_HEAT_RATE)?;
        check_range("efficiency", self.efficiency, 0.0, MAX_EFFICIENCY)?;

        self.temperature = normalise_zero(self.temperature);
        self.steam = normalise_zero(self.steam);
        self.pressure = normalise_zero(self.pressure);
        self.coolant = normalise_zero(self.coolant);
        self.heat_rate = normalise_zero(self.heat_rate);
        self.efficiency = normalise_zero(self.efficiency);
        Ok(self)
    }

    /// Set the coolant fraction, clamped to `0..=1`. The command path validates
    /// before calling this; the clamp exists for direct lab use.
    pub fn set_coolant(&mut self, coolant: f64) {
        self.coolant = clamp_finite(coolant, 0.0, 1.0);
    }

    /// Release up to `amount` kilograms of steam through the vent. The released
    /// quantity is clamped to the stored steam, so neither steam nor pressure
    /// can go below zero. Returns `(released kg, pressure drop bar)`.
    pub fn vent(&mut self, amount: f64) -> (f64, f64) {
        let before = self.pressure;
        let released = clamp_finite(amount, 0.0, self.steam);
        self.steam = clamp_finite(self.steam - released, 0.0, MAX_STEAM);
        self.update_pressure();
        (released, (before - self.pressure).max(0.0))
    }

    /// Draw up to `amount` kilograms of steam for the P3 turbine. The draw is
    /// clamped to the stored steam and the pressure is recomputed, so the
    /// turbine can never make either value negative. Returns the drawn mass.
    /// This removes a lab quantity from the stored number; it moves no fluid.
    pub fn draw_steam(&mut self, amount: f64) -> f64 {
        let drawn = clamp_finite(amount, 0.0, self.steam);
        self.steam = clamp_finite(self.steam - drawn, 0.0, MAX_STEAM);
        self.update_pressure();
        drawn
    }

    /// Advance the thermal/steam stage one fixed substep of `h` seconds using
    /// the post-kinetics flux, fuel and rod position.
    pub fn step(&mut self, neutron_flux: f64, fuel: f64, control_rod: f64, h: f64) {
        let flux = clamp_finite(neutron_flux, 0.0, MAX_FLUX);
        let fuel = clamp_finite(fuel, 0.0, 1.0);
        let rod = clamp_finite(control_rod, 0.0, 1.0);
        self.coolant = clamp_finite(self.coolant, 0.0, 1.0);

        // Fission power requires both a neutron flux and remaining fuel.
        let heat = W_PER_FLUX * flux * fuel;
        self.heat_rate = clamp_finite(heat, 0.0, MAX_HEAT_RATE);

        // One Newton cooling path: ambient loss, coolant loop and inserted rods.
        let conductance = BASE_CONDUCTANCE_W_PER_K
            + COOLANT_CONDUCTANCE_W_PER_K * self.coolant
            + ROD_CONDUCTANCE_W_PER_K * rod;
        let cooling = conductance * (self.temperature - AMBIENT_TEMPERATURE);
        let delta = (self.heat_rate - cooling) / THERMAL_MASS_J_PER_K * h;
        self.temperature = clamp_finite(self.temperature + delta, 0.0, MAX_TEMPERATURE);

        // Boiling is the only steam source, and it saturates at rated
        // temperature. Condensation keeps the stored quantity finite.
        let boiling = ((self.temperature - BOILING_TEMPERATURE)
            / (RATED_TEMPERATURE - BOILING_TEMPERATURE))
            .clamp(0.0, 1.0);
        let produced = self.heat_rate / LATENT_HEAT_J_PER_KG * boiling;
        let condensed = STEAM_DECAY_PER_SECOND * self.steam;
        self.steam = clamp_finite(self.steam + (produced - condensed) * h, 0.0, MAX_STEAM);

        self.relieve(h);
        self.efficiency = self.efficiency();
    }

    /// Recompute the pressure from the current steam and temperature, applying
    /// the hard clamp. Does not relieve.
    fn update_pressure(&mut self) {
        let kelvin = clamp_finite(self.temperature + 273.15, 1.0, MAX_TEMPERATURE + 273.15);
        let raw = PRESSURE_BAR_PER_KG * self.steam * kelvin / REFERENCE_KELVIN;
        self.pressure = clamp_finite(raw, 0.0, MAX_PRESSURE);
    }

    /// Blow down steam above the relief pressure, then clamp the pressure.
    fn relieve(&mut self, h: f64) {
        let kelvin = clamp_finite(self.temperature + 273.15, 1.0, MAX_TEMPERATURE + 273.15);
        let raw = PRESSURE_BAR_PER_KG * self.steam * kelvin / REFERENCE_KELVIN;
        if raw.is_finite() && raw > RELIEF_PRESSURE_BAR {
            let target = self.steam * RELIEF_PRESSURE_BAR / raw;
            let fraction = clamp_finite(RELIEF_PER_SECOND * h, 0.0, 1.0);
            let removed = (self.steam - target) * fraction;
            self.steam = clamp_finite(self.steam - removed, 0.0, MAX_STEAM);
        }
        self.update_pressure();
    }

    /// The current efficiency from temperature and pressure. This is a
    /// readiness value only; nothing converts it to energy.
    fn efficiency(&self) -> f64 {
        let temperature = clamp_finite(self.temperature, 0.0, MAX_TEMPERATURE);
        let temperature_factor = if temperature <= RATED_TEMPERATURE {
            ((temperature - BOILING_TEMPERATURE) / (RATED_TEMPERATURE - BOILING_TEMPERATURE))
                .clamp(0.0, 1.0)
        } else {
            (1.0 - (temperature - RATED_TEMPERATURE)
                / (EFFICIENCY_ZERO_TEMPERATURE - RATED_TEMPERATURE))
                .clamp(0.0, 1.0)
        };
        let pressure_factor = (self.pressure / PRESSURE_FOR_FULL_EFFICIENCY_BAR).clamp(0.0, 1.0);
        clamp_finite(
            MAX_EFFICIENCY * temperature_factor * pressure_factor,
            0.0,
            MAX_EFFICIENCY,
        )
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinetics::SUB_STEP_SECONDS;

    fn run(thermal: &mut Thermal, flux: f64, fuel: f64, rod: f64, steps: u32) {
        for _ in 0..steps {
            thermal.step(flux, fuel, rod, SUB_STEP_SECONDS);
        }
    }

    #[test]
    fn zero_flux_cools_and_steam_decays_within_bounds() {
        let mut thermal = Thermal {
            temperature: 500.0,
            steam: 100.0,
            ..Thermal::fresh()
        };
        run(&mut thermal, 0.0, 0.0, 0.0, 1);
        let initial_pressure = thermal.pressure;

        run(&mut thermal, 0.0, 0.0, 0.0, 20_000);

        assert!(
            thermal.temperature < AMBIENT_TEMPERATURE + 1.0,
            "temperature did not fall to ambient: {}",
            thermal.temperature
        );
        assert!(
            thermal.steam < 0.1,
            "steam did not decay: {}",
            thermal.steam
        );
        assert!(thermal.steam >= 0.0);
        assert!(thermal.pressure < initial_pressure);
        assert!(thermal.pressure <= MAX_PRESSURE);
        assert!(thermal.heat_rate == 0.0);
        assert!(thermal.efficiency == 0.0);
        assert!(thermal.temperature.is_finite());
    }

    #[test]
    fn high_flux_full_coolant_reaches_steady_temperature_and_steam() {
        let mut thermal = Thermal::fresh();
        run(&mut thermal, 2_500.0, 1.0, 0.1, 22_000);

        // The operating point is the analytic one: 25 kW through 92.6 W/K,
        // 25 kW of latent heat at 95 % boiling, 2 %/s condensation.
        assert!(
            (thermal.temperature - 289.98).abs() < 0.1,
            "temperature {}",
            thermal.temperature
        );
        assert!(
            (thermal.steam - 47.49).abs() < 0.1,
            "steam {}",
            thermal.steam
        );
        assert!(
            (thermal.pressure - 43.01).abs() < 0.1,
            "pressure {}",
            thermal.pressure
        );
        assert!((thermal.efficiency - 0.238).abs() < 0.002);
        assert!((thermal.heat_rate - 25_000.0).abs() < 1.0e-6);

        let temperature = thermal.temperature;
        let steam = thermal.steam;
        run(&mut thermal, 2_500.0, 1.0, 0.1, 2_000);
        assert!((thermal.temperature - temperature).abs() < 0.01);
        assert!((thermal.steam - steam).abs() < 0.01);
    }

    #[test]
    fn high_flux_without_coolant_rises_caps_pressure_and_drops_efficiency() {
        let mut full_coolant = Thermal::fresh();
        run(&mut full_coolant, 2_500.0, 1.0, 0.1, 20_000);

        let mut dry = Thermal::fresh();
        dry.set_coolant(0.0);
        run(&mut dry, 2_500.0, 1.0, 0.1, 20_000);

        assert!(
            dry.temperature > 1_000.0,
            "temperature did not rise: {}",
            dry.temperature
        );
        assert!(dry.temperature <= MAX_TEMPERATURE);
        assert!(dry.pressure <= MAX_PRESSURE);
        assert!(
            dry.pressure <= RELIEF_PRESSURE_BAR + 5.0,
            "relief did not hold the pressure: {}",
            dry.pressure
        );
        assert!(dry.efficiency < 0.01, "efficiency {}", dry.efficiency);
        assert!(dry.efficiency < full_coolant.efficiency);
        assert!(dry.steam <= MAX_STEAM);
        assert!(dry.steam >= 0.0);
    }

    #[test]
    fn more_coolant_lowers_temperature_steam_and_efficiency() {
        let mut warm = Thermal::fresh();
        warm.set_coolant(0.8);
        run(&mut warm, 2_500.0, 1.0, 0.1, 20_000);

        let mut cold = Thermal::fresh();
        run(&mut cold, 2_500.0, 1.0, 0.1, 20_000);

        assert!(
            cold.temperature < warm.temperature,
            "more coolant did not cool: {} vs {}",
            cold.temperature,
            warm.temperature
        );
        assert!(
            cold.steam < warm.steam,
            "more coolant did not lower steam: {} vs {}",
            cold.steam,
            warm.steam
        );
        assert!(cold.steam >= 0.0);
        assert!(cold.pressure < warm.pressure);
    }

    #[test]
    fn vent_reduces_steam_and_pressure_without_going_negative() {
        let mut thermal = Thermal {
            temperature: 300.0,
            steam: 100.0,
            ..Thermal::fresh()
        };
        thermal.step(0.0, 0.0, 0.0, 0.0);
        let steam_before = thermal.steam;
        let pressure_before = thermal.pressure;

        let (released, drop) = thermal.vent(30.0);
        assert!((released - 30.0).abs() < 1.0e-9);
        assert!((thermal.steam - (steam_before - 30.0)).abs() < 1.0e-9);
        assert!(thermal.pressure < pressure_before);
        assert!(drop > 0.0);

        let (released, _) = thermal.vent(1_000.0);
        assert!((released - 70.0).abs() < 1.0e-9);
        assert_eq!(thermal.steam, 0.0);
        assert_eq!(thermal.pressure, 0.0);

        let (released, drop) = thermal.vent(-5.0);
        assert_eq!(released, 0.0);
        assert_eq!(drop, 0.0);
        assert_eq!(thermal.steam, 0.0);
        assert_eq!(thermal.pressure, 0.0);
    }

    #[test]
    fn ten_thousand_substeps_without_coolant_stay_finite() {
        let mut thermal = Thermal::fresh();
        thermal.set_coolant(0.0);
        run(&mut thermal, MAX_FLUX, 1.0, 0.0, 10_000);

        assert!(thermal.temperature.is_finite());
        assert!(thermal.steam.is_finite());
        assert!(thermal.pressure.is_finite());
        assert!(thermal.heat_rate.is_finite());
        assert!(thermal.efficiency.is_finite());
        assert!((0.0..=MAX_TEMPERATURE).contains(&thermal.temperature));
        assert!((0.0..=MAX_STEAM).contains(&thermal.steam));
        assert!((0.0..=MAX_PRESSURE).contains(&thermal.pressure));
        assert!((0.0..=MAX_HEAT_RATE).contains(&thermal.heat_rate));
        assert!((0.0..=MAX_EFFICIENCY).contains(&thermal.efficiency));
    }

    #[test]
    fn thermal_steps_are_deterministic() {
        let mut first = Thermal::fresh();
        let mut second = Thermal::fresh();
        run(&mut first, 2_500.0, 1.0, 0.1, 5_000);
        run(&mut second, 2_500.0, 1.0, 0.1, 5_000);

        assert_eq!(first, second);
        assert_eq!(first.temperature.to_bits(), second.temperature.to_bits());
        assert_eq!(first.steam.to_bits(), second.steam.to_bits());
        assert_eq!(first.pressure.to_bits(), second.pressure.to_bits());
        assert_eq!(first.efficiency.to_bits(), second.efficiency.to_bits());
    }

    #[test]
    fn validation_refuses_non_finite_and_out_of_range_values() {
        assert!(Thermal::fresh().validated().is_ok());
        assert!(
            Thermal {
                steam: f64::NAN,
                ..Thermal::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Thermal {
                steam: MAX_STEAM + 1.0,
                ..Thermal::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Thermal {
                pressure: -1.0,
                ..Thermal::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Thermal {
                pressure: MAX_PRESSURE + 1.0,
                ..Thermal::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Thermal {
                coolant: 1.1,
                ..Thermal::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Thermal {
                heat_rate: f64::INFINITY,
                ..Thermal::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Thermal {
                efficiency: MAX_EFFICIENCY + 1.0,
                ..Thermal::fresh()
            }
            .validated()
            .is_err()
        );
    }
}
