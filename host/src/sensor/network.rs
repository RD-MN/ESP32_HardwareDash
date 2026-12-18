use super::NicSample;
use crate::protocol::Screen3Data;

const VIRTUAL_ADAPTER_TOKENS: &[&str] = &[
    "virtual",
    "vpn",
    "loopback",
    "pseudo",
    "vmware",
    "isatap",
    "bluetooth",
    "wsl",
    "veth",
    "hyper-v",
    "npcap",
    "pcap",
    "wan",
    "filter",
    "qos packet scheduler",
    "lightweight",
    "wfp ",
    "kernel",
    "depurador",
    "*",
];

pub fn is_physical_nic(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    !VIRTUAL_ADAPTER_TOKENS.iter().any(|tok| low.contains(tok))
}

#[derive(Default)]
pub struct NetworkTracker {
    last_nic: Option<String>,
    down_peak: u64,
    up_peak: u64,
}

impl NetworkTracker {
    pub fn physical_nic_names(nics: &[NicSample]) -> Vec<String> {
        nics.iter()
            .filter(|n| is_physical_nic(&n.name))
            .map(|n| n.name.clone())
            .collect()
    }

    pub fn select(&mut self, nics: &[NicSample], mode: &str, unit: &str) -> Screen3Data {
        let physical: Vec<&NicSample> = nics.iter().filter(|n| is_physical_nic(&n.name)).collect();

        let chosen: Option<&NicSample> = if mode.eq_ignore_ascii_case("auto") || mode.is_empty() {
            let busiest = physical
                .iter()
                .copied()
                .max_by_key(|n| n.down_bps + n.up_bps);

            match busiest {
                Some(n) if n.down_bps + n.up_bps > 0 => Some(n),
                _ => self
                    .last_nic
                    .as_ref()
                    .and_then(|prev| physical.iter().copied().find(|n| &n.name == prev))
                    .or_else(|| physical.first().copied()),
            }
        } else {
            physical
                .iter()
                .copied()
                .find(|n| n.name == mode)
                .or_else(|| physical.first().copied())
        };

        let Some(nic) = chosen else {
            return Screen3Data {
                nic: "No NIC".into(),
                down: 0,
                up: 0,
                down_pk: self.down_peak,
                up_pk: self.up_peak,
                unit: unit.to_string(),
            };
        };

        if self.last_nic.as_deref() != Some(&nic.name) {
            self.last_nic = Some(nic.name.clone());
            self.down_peak = 0;
            self.up_peak = 0;
        }
        self.down_peak = self.down_peak.max(nic.down_bps);
        self.up_peak = self.up_peak.max(nic.up_bps);

        Screen3Data {
            nic: nic.name.clone(),
            down: nic.down_bps,
            up: nic.up_bps,
            down_pk: self.down_peak,
            up_pk: self.up_peak,
            unit: unit.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str, down: u64, up: u64) -> NicSample {
        NicSample {
            name: name.into(),
            is_wifi: name.to_ascii_lowercase().contains("wi-fi"),
            down_bps: down,
            up_bps: up,
            util: 0.0,
        }
    }

    #[test]
    fn filters_virtual_adapters() {
        assert!(!is_physical_nic("vEthernet (WSL (Hyper-V firewall))"));
        assert!(!is_physical_nic("VMware Virtual Ethernet Adapter"));
        assert!(!is_physical_nic("Npcap Loopback Adapter"));
        assert!(!is_physical_nic("Ethernet 5-WFP Native MAC Layer LightWeight Filter-0000"));
        assert!(!is_physical_nic("Ethernet 5-QoS Packet Scheduler-0000"));
        assert!(!is_physical_nic("Conexión de área local* 1"));
        assert!(!is_physical_nic("Ethernet (depurador de kernel)"));
        assert!(!is_physical_nic(""));
        assert!(!is_physical_nic("   "));
        assert!(is_physical_nic("Ethernet 5"));
        assert!(is_physical_nic("Wi-Fi 3"));
        assert!(is_physical_nic("Realtek Gaming GbE Family Controller"));
        assert!(is_physical_nic("Intel(R) Wi-Fi 6 AX200"));
    }

    #[test]
    fn auto_selects_busiest_physical_nic_and_tracks_peaks() {
        let mut tracker = NetworkTracker::default();
        let nics = vec![
            sample("vEthernet (WSL)", 999_999, 999_999),
            sample("Ethernet", 1_000_000, 200_000),
            sample("Wi-Fi", 15_000_000, 3_000_000),
        ];

        let s1 = tracker.select(&nics, "auto", "Mbps");
        assert_eq!(s1.nic, "Wi-Fi");
        assert_eq!(s1.down_pk, 15_000_000);

        // When traffic drops to zero, stays sticky on Wi-Fi and retains peak
        let idle = vec![sample("Ethernet", 0, 0), sample("Wi-Fi", 0, 0)];
        let s2 = tracker.select(&idle, "auto", "Mbps");
        assert_eq!(s2.nic, "Wi-Fi");
        assert_eq!(s2.down_pk, 15_000_000);
    }
}
