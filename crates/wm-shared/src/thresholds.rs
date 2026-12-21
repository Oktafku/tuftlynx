//! Threshold values with their sources. Values are indicative alarm points, not legal assessments.
//!
//! Noise exposure limits are written as daily A-weighted sound exposure in Pa²·s: E = p0² · 10^(L/10) · 28 800 s,
//! with p0 = 20 µPa. Paragraph references: `packs/` in the repository root.

/// Reference sound pressure, 20 µPa.
pub const P0_PA: f64 = 20e-6;
/// Seconds in the 8-hour reference day of `L_EX,8h`.
pub const EIGHT_HOURS_S: f64 = 28_800.0;

/// Noise warning: daily exposure equal to `L_EX,8h` 80 dB(A). Directive 2003/10/EC Art. 3(1)(c), lower exposure
/// action value. WM-ALM-01.
pub const NOISE_WARNING_PA2S: f64 = 1.15e3;
/// Noise alarm: daily exposure 3.64 x 10^3 Pa²·s, `L_EX,8h` 85 dB. Dz.U. 2018 poz. 1286, zał. 2 A.1.3 (NDN);
/// Directive 2003/10/EC Art. 3(1)(b). WM-ALM-02.
pub const NOISE_ALARM_PA2S: f64 = 3.64e3;
/// Re-measurement advisory: half the NDN as exposure. Dz.U. 2011 nr 33 poz. 166 § 13 ust. 1 (reading
/// chosen 2026-12-19, to confirm with an accredited lab; docs/open-points.md L6). WM-ALM-11.
pub const NOISE_REMEASURE_PA2S: f64 = NOISE_ALARM_PA2S / 2.0;
/// Maximum A-weighted level, dB. Dz.U. 2018 poz. 1286, zał. 2 A.1.4. WM-ALM-03.
pub const LAMAX_ALARM_DB: f64 = 115.0;
/// C-weighted peak level, dB. Dz.U. 2018 poz. 1286, zał. 2 A.1.5. WM-ALM-04.
pub const LCPEAK_ALARM_DB: f64 = 135.0;

/// Minimum temperature for light physical work and offices, °C. Dz.U. 1997 nr 129 poz. 844 § 30. WM-ALM-05.
pub const MIN_TEMP_LIGHT_WORK_C: f64 = 18.0;
/// Minimum temperature for other work rooms, °C. Dz.U. 1997 nr 129 poz. 844 § 30. WM-ALM-05.
pub const MIN_TEMP_OTHER_WORK_C: f64 = 14.0;
/// Hysteresis before a temperature alert clears, °C. Design choice, WM-ALM-05, WM-ALM-12, WM-ALM-13.
pub const TEMP_HYSTERESIS_C: f64 = 0.5;
/// Work-room temperature above which the employer must act when the heat comes from the weather, °C.
/// Dz.U. 1997 nr 129 poz. 844 § 30a ust. 3 (added by Dz.U. 2026 poz. 927, from 2027-01-11). WM-ALM-12.
pub const HEAT_DUTY_C: f64 = 28.0;
/// The same for heavy physical work (more than 1500 kcal per shift for men, 1000 kcal for women), °C. § 30a ust. 3.
/// WM-ALM-12.
pub const HEAT_DUTY_HEAVY_WORK_C: f64 = 25.0;
/// Highest work-room temperature unless technology rules it out, °C. § 30a ust. 1. WM-ALM-13.
pub const MAX_TEMP_C: f64 = 35.0;

/// Ventilation advisory, ppm. Hygiene guide value, not a legal limit: top of the "hygienically harmless" band of the
/// German Environment Agency's indoor-air guide values for CO2 (AIR, 2008; list of 2022-07-04). WM-ALM-06.
pub const CO2_VENTILATION_PPM: f64 = 1_000.0;
/// CO2 NDS, 8-hour TWA, mg/m³. Dz.U. 2018 poz. 1286, zał. 1 item 205 (as replaced by Dz.U. 2026 poz. 447). WM-ALM-07.
pub const CO2_NDS_MG_M3: f64 = 9_000.0;
/// CO2 NDSCh, 15-minute TWA, mg/m³. Dz.U. 2018 poz. 1286, zał. 1 item 205 (as replaced by Dz.U. 2026 poz. 447). WM-ALM-08.
pub const CO2_NDSCH_MG_M3: f64 = 27_000.0;
/// Molar mass of CO2, g/mol.
const CO2_MOLAR_MASS_G: f64 = 44.01;
/// Molar volume of an ideal gas at 20 °C and 1013.25 hPa, litres (R · 293.15 K / 101 325 Pa). These are the
/// reference conditions zał. 1 gives for mg/m³: 293 K and 101.3 kPa (760 mm Hg).
const MOLAR_VOLUME_20C_L: f64 = 24.055;

/// Converts a CO2 concentration from mg/m³ to ppm at 20 °C and 1013.25 hPa.
pub fn co2_mg_m3_to_ppm(mg_m3: f64) -> f64 {
    mg_m3 * MOLAR_VOLUME_20C_L / CO2_MOLAR_MASS_G
}

/// Converts a CO2 concentration from ppm to mg/m³ at 20 °C and 1013.25 hPa.
pub fn co2_ppm_to_mg_m3(ppm: f64) -> f64 {
    ppm * CO2_MOLAR_MASS_G / MOLAR_VOLUME_20C_L
}

/// Largest ratio of mean illuminance between adjacent rooms. Dz.U. 1997 nr 129 poz. 844 § 27 ust. 1. WM-ALM-10.
pub const ILLUMINANCE_RATIO_MAX: f64 = 5.0;

/// The notice every alert and export carries (WM-FUN-09).
pub const INDICATIVE_NOTICE: &str =
    "Indicative reading from continuous monitoring, not an accredited measurement of personal exposure.";

#[cfg(test)]
mod tests {
    use super::{EIGHT_HOURS_S, NOISE_ALARM_PA2S, NOISE_WARNING_PA2S, P0_PA, co2_mg_m3_to_ppm};

    fn exposure_for_level(db: f64) -> f64 {
        P0_PA * P0_PA * 10f64.powf(db / 10.0) * EIGHT_HOURS_S
    }

    #[test]
    fn noise_exposure_limits_match_the_regulation_levels() {
        // The regulation states 85 dB and 3.64 x 10^3 Pa²·s side by side; the directive states 80 dB(A).
        assert!((exposure_for_level(85.0) - NOISE_ALARM_PA2S).abs() < 5.0, "85 dB");
        assert!((exposure_for_level(80.0) - NOISE_WARNING_PA2S).abs() < 5.0, "80 dB");
    }

    #[test]
    fn co2_limits_convert_to_the_ppm_values_in_the_requirements() {
        assert!((co2_mg_m3_to_ppm(9_000.0) - 4_920.0).abs() < 1.0, "NDS");
        assert!(
            (co2_mg_m3_to_ppm(27_000.0) - 14_760.0).abs() < 5.0,
            "NDSCh (rounded to 10 ppm)"
        );
    }
}
