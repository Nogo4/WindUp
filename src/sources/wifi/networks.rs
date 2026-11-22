//! The networks in range, as Windows lists them: once per adapter, and a network with a profile
//! once with it and once without.

use crate::model::WifiNetwork;

/// One entry per name, strongest first. Hidden networks, which have no name, are left out.
pub fn merge(seen: impl IntoIterator<Item = WifiNetwork>) -> Vec<WifiNetwork> {
    let mut networks: Vec<WifiNetwork> = Vec::new();
    for network in seen {
        if network.ssid.is_empty() {
            continue;
        }
        match networks.iter_mut().find(|known| known.ssid == network.ssid) {
            Some(known) => {
                known.signal = known.signal.max(network.signal);
                known.secured |= network.secured;
                known.known |= network.known;
                known.connected |= network.connected;
            }
            None => networks.push(network),
        }
    }
    networks.sort_by(|a, b| b.signal.cmp(&a.signal).then_with(|| a.ssid.cmp(&b.ssid)));
    networks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(ssid: &str, signal: u8, known: bool) -> WifiNetwork {
        WifiNetwork {
            ssid: ssid.into(),
            signal,
            secured: true,
            known,
            connected: false,
        }
    }

    #[test]
    fn keeps_one_entry_per_name_strongest_first() {
        let merged = merge([
            network("box", 40, true),
            network("", 90, false),
            network("cafe", 70, false),
            network("box", 60, false),
        ]);
        assert_eq!(
            merged,
            [network("cafe", 70, false), network("box", 60, true)]
        );
    }
}
