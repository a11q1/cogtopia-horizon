//! Numeric turbine and electric stage of the reactor controller.
//!
//! This is the P3 extension of the P2 thermal/steam controller. It is not a
//! second block, it has no fluid capability, it does not create or consume a
//! Create rotation, and it is not connected to Power Grid. The whole stage
//! lives in the same block entity payload as the reactor and advances once per
//! fixed 20 ms substep, after the thermal stage.
//!
//! # Model
//!
//! The turbine reads the stored steam pressure, temperature and steam quantity
//! from [`Thermal`]. It derives a steam admission `flow` and a no-load speed
//! target, then integrates the shaft speed with a first-order lag:
//!
//! ```text
//! steam_factor  = steam / (steam + 1)                         [0..1]
//! flow          = min(0.005 * pressure, 10, steam / h) * steam_factor  [kg/s]
//! rpm_target    = 60 * pressure * (1 - 0.10 * load) * steam_factor
//! rpm          += (rpm_target - rpm) * (1 - exp(-h / 2.0))     [rev/min]
//! ```
//!
//! The turbine efficiency combines the same temperature window as the thermal
//! stage with a pressure factor and an overpressure penalty:
//!
//! ```text
//! temp_factor     = 0 -> 1 between 100 and 300 °C,
//!                   then 1 -> 0 between 300 and 900 °C
//! pressure_factor = clamp(pressure / 40, 0, 1)
//! overpressure    = 1 below 60 bar, then 1 -> 0.2 between 60 and 180 bar
//! efficiency      = 0.45 * temp_factor * pressure_factor * overpressure
//! ```
//!
//! Shaft and electric power are then:
//!
//! ```text
//! shaft_power_kw    = pressure * flow * 2.0 * efficiency       [kW]
//! electric_power_kw = shaft_power_kw * 0.95 * load             [kW]
//! ```
//!
//! `load` is the commanded electrical load fraction (`0..=1`). At `load = 0`
//! the generator is disconnected: electric power is zero and no steam is
//! drawn, but the shaft still spins on the stored pressure (freewheel). The
//! stored steam is drawn in proportion to `load` only, so a controller that
//! never receives `/goingnuclear turbine` keeps its P2 steam behaviour exactly.
//! This is a lab convention, not a fluid simulation: no steam is moved through
//! a pipe and the drawn quantity is simply removed from the stored number.
//!
//! All values are `f64`, deterministic, and clamped to finite documented
//! ranges. A `NaN` intermediate is replaced by the lower bound. There is no
//! panic path and no random source in this module.

use crate::kinetics::{MAX_TEMPERATURE, clamp_finite, normalise_zero};
use crate::thermal::{
    BOILING_TEMPERATURE, EFFICIENCY_ZERO_TEMPERATURE, MAX_PRESSURE, MAX_STEAM, RATED_TEMPERATURE,
    Thermal,
};

/// Upper bound for the shaft speed, in revolutions per minute.
pub const MAX_RPM: f64 = 3_600.0;
/// Upper bound for the shaft power, in kilowatts, matching the NBT codec.
pub const MAX_SHAFT_POWER_KW: f64 = 1_000_000.0;
/// Upper bound for the electric power, in kilowatts, matching the NBT codec.
pub const MAX_ELECTRIC_POWER_KW: f64 = 1_000_000.0;
/// Upper bound for the computed turbine efficiency.
pub const MAX_TURBINE_EFFICIENCY: f64 = 0.45;
/// Steam admission per bar of pressure at full availability, in kg/s.
pub const FLOW_PER_BAR_KG_S: f64 = 0.005;
/// Hard cap on the derived steam admission, in kg/s.
pub const MAX_STEAM_FLOW_KG_S: f64 = 10.0;
/// Steam quantity at which availability reaches one half, in kilograms.
pub const STEAM_REFERENCE_KG: f64 = 1.0;
/// No-load speed per bar of pressure, in revolutions per minute.
pub const RPM_PER_BAR: f64 = 60.0;
/// Speed droop at full load, as a fraction of the no-load target.
pub const RPM_DROOP: f64 = 0.10;
/// First-order time constant of the shaft speed, in seconds.
pub const RPM_TIME_CONSTANT_S: f64 = 2.0;
/// Shaft power per bar and kilogram per second at full efficiency, in kW.
pub const SHAFT_KW_PER_BAR_FLOW: f64 = 2.0;
/// Generator conversion efficiency between shaft and electric power.
pub const GENERATOR_EFFICIENCY: f64 = 0.95;
/// Pressure at which the efficiency pressure factor reaches one, in bar.
pub const TURBINE_FULL_PRESSURE_BAR: f64 = 40.0;
/// Pressure at which the overpressure penalty starts, in bar.
pub const OVERPRESSURE_ONSET_BAR: f64 = 60.0;
/// Pressure at which the overpressure penalty reaches its floor, in bar.
pub const OVERPRESSURE_ZERO_BAR: f64 = 180.0;
/// Lowest overpressure factor, so a hot relief state still has a small margin.
pub const MIN_OVERPRESSURE_FACTOR: f64 = 0.2;

/// The complete persisted turbine/electric state.
#[derive(Clone, Debug, PartialEq)]
pub struct Turbine {
    /// Shaft speed, in revolutions per minute, `0..=MAX_RPM`.
    pub rpm: f64,
    /// Mechanical shaft power, in kilowatts, `0..=MAX_SHAFT_POWER_KW`.
    pub shaft_power_kw: f64,
    /// Electric power after the generator, in kilowatts, `0..=MAX_ELECTRIC_POWER_KW`.
    pub electric_power_kw: f64,
    /// Commanded electrical load fraction, `0..=1`.
    pub load: f64,
    /// Computed turbine efficiency, `0..=MAX_TURBINE_EFFICIENCY`.
    pub efficiency: f64,
}

impl Turbine {
    /// A stopped, unloaded turbine with no stored power.
    pub fn fresh() -> Self {
        Self {
            rpm: 0.0,
            shaft_power_kw: 0.0,
            electric_power_kw: 0.0,
            load: 0.0,
            efficiency: 0.0,
        }
    }

    /// Validate every stored value and normalise negative zero.
    pub fn validated(mut self) -> Result<Self, String> {
        check_range("turbine_rpm", self.rpm, 0.0, MAX_RPM)?;
        check_range(
            "shaft_power_kw",
            self.shaft_power_kw,
            0.0,
            MAX_SHAFT_POWER_KW,
        )?;
        check_range(
            "electric_power_kw",
            self.electric_power_kw,
            0.0,
            MAX_ELECTRIC_POWER_KW,
        )?;
        check_range("turbine_load", self.load, 0.0, 1.0)?;
        check_range(
            "turbine_efficiency",
            self.efficiency,
            0.0,
            MAX_TURBINE_EFFICIENCY,
        )?;

        self.rpm = normalise_zero(self.rpm);
        self.shaft_power_kw = normalise_zero(self.shaft_power_kw);
        self.electric_power_kw = normalise_zero(self.electric_power_kw);
        self.load = normalise_zero(self.load);
        self.efficiency = normalise_zero(self.efficiency);
        Ok(self)
    }

    /// Set the electrical load fraction, clamped to `0..=1`. The command path
    /// validates before calling this; the clamp exists for direct lab use.
    pub fn set_load(&mut self, load: f64) {
        self.load = clamp_finite(load, 0.0, 1.0);
    }

    /// Advance the turbine one fixed substep of `h` seconds against the stored
    /// thermal state. The turbine draws steam from `thermal` only in proportion
    /// to the commanded load, so `load = 0` leaves the P2 steam state untouched.
    pub fn step(&mut self, thermal: &mut Thermal, h: f64) {
        let h = clamp_finite(h, 0.0, 1.0);
        self.load = clamp_finite(self.load, 0.0, 1.0);

        let pressure = clamp_finite(thermal.pressure, 0.0, MAX_PRESSURE);
        let steam = clamp_finite(thermal.steam, 0.0, MAX_STEAM);
        let temperature = clamp_finite(thermal.temperature, 0.0, MAX_TEMPERATURE);

        // Availability falls smoothly to zero with the stored steam. The
        // `steam / h` bound is the physical admission limit: a substep cannot
        // draw more steam than the controller stores.
        let steam_factor = steam / (steam + STEAM_REFERENCE_KG);
        let stored_limit = if h > 0.0 { steam / h } else { 0.0 };
        let flow = (FLOW_PER_BAR_KG_S * pressure * steam_factor)
            .min(MAX_STEAM_FLOW_KG_S)
            .min(stored_limit);
        let flow = clamp_finite(flow, 0.0, MAX_STEAM_FLOW_KG_S);

        let efficiency = efficiency_at(temperature, pressure);
        self.efficiency = efficiency;

        // The no-load target is set by pressure and availability; load adds a
        // small droop, so a loaded turbine runs a little slower but still spins.
        let target = clamp_finite(
            RPM_PER_BAR * pressure * (1.0 - RPM_DROOP * self.load) * steam_factor,
            0.0,
            MAX_RPM,
        );
        let response = if h > 0.0 {
            1.0 - (-h / RPM_TIME_CONSTANT_S).exp()
        } else {
            0.0
        };
        self.rpm = clamp_finite(self.rpm + (target - self.rpm) * response, 0.0, MAX_RPM);

        let shaft = clamp_finite(
            pressure * flow * SHAFT_KW_PER_BAR_FLOW * efficiency,
            0.0,
            MAX_SHAFT_POWER_KW,
        );
        self.shaft_power_kw = shaft;
        self.electric_power_kw = clamp_finite(
            shaft * GENERATOR_EFFICIENCY * self.load,
            0.0,
            MAX_ELECTRIC_POWER_KW,
        );

        // Electrical load is the only steam draw in this lab model. The
        // quantity is removed from the stored steam and the pressure is
        // recomputed, so the next substep sees the lower availability.
        let draw = flow * self.load * h;
        if draw > 0.0 && thermal.steam > 0.0 {
            thermal.draw_steam(draw);
        }
    }
}

/// The turbine efficiency at a temperature and pressure, bounded to
/// `0..=MAX_TURBINE_EFFICIENCY`. Cold steam, no pressure and deep overpressure
/// all drive it to zero or to the documented penalty floor.
pub fn efficiency_at(temperature: f64, pressure: f64) -> f64 {
    let temperature = clamp_finite(temperature, 0.0, MAX_TEMPERATURE);
    let pressure = clamp_finite(pressure, 0.0, MAX_PRESSURE);
    let temperature_factor = if temperature <= RATED_TEMPERATURE {
        ((temperature - BOILING_TEMPERATURE) / (RATED_TEMPERATURE - BOILING_TEMPERATURE))
            .clamp(0.0, 1.0)
    } else {
        (1.0 - (temperature - RATED_TEMPERATURE)
            / (EFFICIENCY_ZERO_TEMPERATURE - RATED_TEMPERATURE))
            .clamp(0.0, 1.0)
    };
    let pressure_factor = (pressure / TURBINE_FULL_PRESSURE_BAR).clamp(0.0, 1.0);
    let overpressure_factor = if pressure <= OVERPRESSURE_ONSET_BAR {
        1.0
    } else {
        (1.0 - (pressure - OVERPRESSURE_ONSET_BAR)
            / (OVERPRESSURE_ZERO_BAR - OVERPRESSURE_ONSET_BAR))
            .clamp(MIN_OVERPRESSURE_FACTOR, 1.0)
    };
    clamp_finite(
        MAX_TURBINE_EFFICIENCY * temperature_factor * pressure_factor * overpressure_factor,
        0.0,
        MAX_TURBINE_EFFICIENCY,
    )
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
    use crate::kinetics::{MAX_FLUX, SUB_STEP_SECONDS};
    use crate::thermal::Thermal;

    fn nominal_thermal() -> Thermal {
        Thermal {
            temperature: 289.98,
            steam: 47.49,
            pressure: 43.01,
            coolant: 1.0,
            heat_rate: 25_000.0,
            efficiency: 0.238,
        }
    }

    fn run(turbine: &mut Turbine, thermal: &mut Thermal, steps: u32) {
        for _ in 0..steps {
            turbine.step(thermal, SUB_STEP_SECONDS);
        }
    }

    #[test]
    fn steam_pressure_drives_rpm_toward_a_bounded_target() {
        let mut thermal = nominal_thermal();
        let mut turbine = Turbine::fresh();

        run(&mut turbine, &mut thermal, 5_000);

        assert!(
            (2_400.0..=2_600.0).contains(&turbine.rpm),
            "rpm {} outside the expected target",
            turbine.rpm
        );
        assert!(turbine.rpm <= MAX_RPM);
        assert!(turbine.shaft_power_kw > 0.0);
        assert_eq!(turbine.electric_power_kw, 0.0, "load 0 must not generate");

        let settled = turbine.rpm;
        run(&mut turbine, &mut thermal, 1_000);
        assert!((turbine.rpm - settled).abs() < 0.01);
    }

    #[test]
    fn load_scales_electric_power_and_no_load_freewheels() {
        let mut idle_thermal = nominal_thermal();
        let mut idle = Turbine::fresh();
        idle.set_load(0.0);
        run(&mut idle, &mut idle_thermal, 1_000);

        let mut half_thermal = nominal_thermal();
        let mut half = Turbine::fresh();
        half.set_load(0.5);
        run(&mut half, &mut half_thermal, 300);

        let mut full_thermal = nominal_thermal();
        let mut full = Turbine::fresh();
        full.set_load(1.0);
        run(&mut full, &mut full_thermal, 300);

        assert!(idle.rpm > 2_000.0, "a freewheeling turbine must spin");
        assert_eq!(idle.electric_power_kw, 0.0);
        assert!(half.electric_power_kw > 0.0);
        assert!(
            full.electric_power_kw > half.electric_power_kw,
            "full load {} did not exceed half load {}",
            full.electric_power_kw,
            half.electric_power_kw
        );
        assert!(full.electric_power_kw <= full.shaft_power_kw * GENERATOR_EFFICIENCY);
        assert!(half.electric_power_kw <= half.shaft_power_kw * GENERATOR_EFFICIENCY);
    }

    #[test]
    fn zero_steam_stops_rpm_shaft_and_electric_power() {
        let mut thermal = Thermal {
            temperature: 300.0,
            steam: 0.0,
            pressure: 0.0,
            ..Thermal::fresh()
        };
        let mut turbine = Turbine {
            rpm: 3_000.0,
            ..Turbine::fresh()
        };
        turbine.set_load(1.0);

        run(&mut turbine, &mut thermal, 10_000);

        assert!(turbine.rpm < 1.0e-6, "rpm did not fall: {}", turbine.rpm);
        assert_eq!(turbine.shaft_power_kw, 0.0);
        assert_eq!(turbine.electric_power_kw, 0.0);
        assert_eq!(turbine.efficiency, 0.0);
        assert!(turbine.rpm.is_finite());
    }

    #[test]
    fn overpressure_relief_holds_pressure_and_drops_efficiency() {
        let nominal_efficiency = efficiency_at(289.98, 43.01);
        assert!(nominal_efficiency > 0.4);

        let deep = efficiency_at(289.98, 300.0);
        assert!(
            deep < 0.1,
            "deep overpressure kept efficiency {deep}, expected the penalty floor"
        );

        let mut thermal = Thermal {
            temperature: 289.98,
            steam: 1_000.0,
            pressure: 300.0,
            coolant: 1.0,
            heat_rate: 25_000.0,
            efficiency: 0.238,
        };
        for _ in 0..1_000 {
            thermal.step(2_500.0, 1.0, 0.1, SUB_STEP_SECONDS);
        }
        assert!(
            thermal.pressure <= OVERPRESSURE_ONSET_BAR + 5.0,
            "relief did not hold the pressure: {}",
            thermal.pressure
        );
        assert!(thermal.pressure <= MAX_PRESSURE);

        let relieved_efficiency = efficiency_at(thermal.temperature, thermal.pressure);
        assert!(
            relieved_efficiency < MAX_TURBINE_EFFICIENCY,
            "overpressure did not reduce efficiency: {relieved_efficiency}"
        );
        assert!(relieved_efficiency <= nominal_efficiency);
    }

    #[test]
    fn efficiency_is_bounded_for_extreme_inputs() {
        for temperature in [
            f64::NAN,
            f64::NEG_INFINITY,
            0.0,
            50.0,
            100.0,
            300.0,
            900.0,
            MAX_TEMPERATURE,
        ] {
            for pressure in [
                f64::NAN,
                f64::NEG_INFINITY,
                0.0,
                1.0,
                43.0,
                60.0,
                180.0,
                MAX_PRESSURE,
            ] {
                let efficiency = efficiency_at(temperature, pressure);
                assert!(efficiency.is_finite(), "{temperature}/{pressure}");
                assert!((0.0..=MAX_TURBINE_EFFICIENCY).contains(&efficiency));
            }
        }
        assert_eq!(efficiency_at(50.0, 43.0), 0.0);
        assert_eq!(efficiency_at(289.98, 0.0), 0.0);
        assert_eq!(efficiency_at(MAX_TEMPERATURE, 43.0), 0.0);
    }

    #[test]
    fn ten_thousand_substeps_stay_finite() {
        let mut thermal = Thermal::fresh();
        let mut turbine = Turbine::fresh();
        turbine.set_load(1.0);

        for _ in 0..10_000 {
            thermal.step(MAX_FLUX, 1.0, 0.0, SUB_STEP_SECONDS);
            turbine.step(&mut thermal, SUB_STEP_SECONDS);
        }

        assert!(turbine.rpm.is_finite());
        assert!(turbine.shaft_power_kw.is_finite());
        assert!(turbine.electric_power_kw.is_finite());
        assert!(turbine.load.is_finite());
        assert!(turbine.efficiency.is_finite());
        assert!((0.0..=MAX_RPM).contains(&turbine.rpm));
        assert!((0.0..=MAX_SHAFT_POWER_KW).contains(&turbine.shaft_power_kw));
        assert!((0.0..=MAX_ELECTRIC_POWER_KW).contains(&turbine.electric_power_kw));
        assert!((0.0..=1.0).contains(&turbine.load));
        assert!((0.0..=MAX_TURBINE_EFFICIENCY).contains(&turbine.efficiency));
        assert!(thermal.steam.is_finite());
        assert!(thermal.pressure.is_finite());
        assert!(thermal.temperature.is_finite());
    }

    #[test]
    fn turbine_steps_are_deterministic() {
        let mut first_thermal = nominal_thermal();
        let mut second_thermal = nominal_thermal();
        let mut first = Turbine::fresh();
        let mut second = Turbine::fresh();
        first.set_load(0.7);
        second.set_load(0.7);

        run(&mut first, &mut first_thermal, 2_000);
        run(&mut second, &mut second_thermal, 2_000);

        assert_eq!(first, second);
        assert_eq!(first.rpm.to_bits(), second.rpm.to_bits());
        assert_eq!(
            first.shaft_power_kw.to_bits(),
            second.shaft_power_kw.to_bits()
        );
        assert_eq!(
            first.electric_power_kw.to_bits(),
            second.electric_power_kw.to_bits()
        );
        assert_eq!(first.efficiency.to_bits(), second.efficiency.to_bits());
        assert_eq!(
            first_thermal.pressure.to_bits(),
            second_thermal.pressure.to_bits()
        );
        assert_eq!(
            first_thermal.steam.to_bits(),
            second_thermal.steam.to_bits()
        );
    }

    #[test]
    fn validation_refuses_non_finite_and_out_of_range_values() {
        assert!(Turbine::fresh().validated().is_ok());
        assert!(
            Turbine {
                rpm: f64::NAN,
                ..Turbine::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Turbine {
                rpm: MAX_RPM + 1.0,
                ..Turbine::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Turbine {
                shaft_power_kw: -1.0,
                ..Turbine::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Turbine {
                electric_power_kw: MAX_ELECTRIC_POWER_KW + 1.0,
                ..Turbine::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Turbine {
                load: 1.1,
                ..Turbine::fresh()
            }
            .validated()
            .is_err()
        );
        assert!(
            Turbine {
                efficiency: MAX_TURBINE_EFFICIENCY + 1.0,
                ..Turbine::fresh()
            }
            .validated()
            .is_err()
        );

        let mut clamped = Turbine::fresh();
        clamped.set_load(f64::NAN);
        assert_eq!(clamped.load, 0.0);
        clamped.set_load(-1.0);
        assert_eq!(clamped.load, 0.0);
        clamped.set_load(2.0);
        assert_eq!(clamped.load, 1.0);
    }
}
