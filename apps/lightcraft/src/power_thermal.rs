//! Low Power Mode and thermal pressure (macOS): automatic background preheating pauses under either.

use lightcraft_ui_egui::PowerThermalState;
use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState};

/// The machine's Low Power Mode and thermal reduction status.
pub fn system() -> Option<PowerThermalState> {
    let info = NSProcessInfo::processInfo();
    let low_power = info.isLowPowerModeEnabled();
    let thermal_throttled = matches!(info.thermalState(), NSProcessInfoThermalState::Serious | NSProcessInfoThermalState::Critical);
    Some(PowerThermalState { low_power, thermal_throttled })
}

#[cfg(test)]
mod tests {
    use super::system;

    #[test]
    fn the_system_state_is_available() {
        assert!(system().is_some());
    }
}
