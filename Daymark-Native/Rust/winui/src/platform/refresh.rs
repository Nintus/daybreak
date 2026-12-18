//! Local Windows hints only. Never probe a network address to check for
//! connectivity. A user can always request an explicit read.
use windows_sys::Win32::{
    NetworkManagement::IpHelper::GetNetworkConnectivityHint,
    Networking::WinSock::*,
    System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
};

pub fn pause_reason(allow_metered: bool) -> Option<&'static str> {
    let mut connection = NL_NETWORK_CONNECTIVITY_HINT::default();
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: both structures are valid writable outputs for the duration
    // of these synchronous calls. Ignore the result of an unavailable hint.
    let network = unsafe { GetNetworkConnectivityHint(&mut connection) == 0 }.then_some(connection);
    let power = unsafe { GetSystemPowerStatus(&mut power) != 0 }.then_some(power);
    reason(network, power, allow_metered)
}
fn reason(
    network: Option<NL_NETWORK_CONNECTIVITY_HINT>,
    power: Option<SYSTEM_POWER_STATUS>,
    allow_metered: bool,
) -> Option<&'static str> {
    if let Some(info) = network {
        if [
            NetworkConnectivityLevelHintNone,
            NetworkConnectivityLevelHintLocalAccess,
            NetworkConnectivityLevelHintConstrainedInternetAccess,
        ]
        .contains(&info.ConnectivityLevel)
        {
            return Some("No internet connection");
        }
        if info.Roaming || info.OverDataLimit || info.ApproachingDataLimit {
            return Some("Roaming or near the data limit");
        }
        if !allow_metered
            && [
                NetworkConnectivityCostHintFixed,
                NetworkConnectivityCostHintVariable,
            ]
            .contains(&info.ConnectivityCost)
        {
            return Some("Metered connection");
        }
    }
    if power.is_some_and(|p| {
        p.SystemStatusFlag == 1 || (p.ACLineStatus == 0 && p.BatteryLifePercent <= 15)
    }) {
        return Some("Energy saver or low battery");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn background_policies_yield_to_offline_metered_roaming_and_energy_saver() {
        let mut info = NL_NETWORK_CONNECTIVITY_HINT {
            ConnectivityCost: NetworkConnectivityCostHintFixed,
            ..Default::default()
        };
        assert!(reason(Some(info), None, false).is_some());
        assert_eq!(reason(Some(info), None, true), None);
        info.Roaming = true;
        assert!(reason(Some(info), None, true).is_some());
        info.Roaming = false;
        info.ConnectivityLevel = NetworkConnectivityLevelHintLocalAccess;
        assert!(reason(Some(info), None, true).is_some());
        let mut power = SYSTEM_POWER_STATUS {
            ACLineStatus: 0,
            BatteryLifePercent: 255,
            ..Default::default()
        };
        assert_eq!(reason(None, Some(power), false), None);
        power.BatteryLifePercent = 14;
        assert!(reason(None, Some(power), false).is_some());
        power.ACLineStatus = 1;
        assert_eq!(reason(None, Some(power), false), None);
        power.SystemStatusFlag = 1;
        assert!(reason(None, Some(power), true).is_some());
        assert_eq!(reason(None, None, false), None);
    }
}
