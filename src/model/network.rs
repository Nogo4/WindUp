//! The network connection, as carried by events.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionKind {
    Ethernet,
    WiFi,
    /// A mobile network (4G/5G modem or SIM).
    Cellular,
    /// Anything else, such as a VPN or a phone shared over USB.
    Other,
}

/// How far the connection reaches, as the network icon of the taskbar shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Connected to a network that does not reach the Internet.
    Local,
    /// The Internet is only partly reachable, typically behind a captive portal (hotel, train).
    Limited,
    Internet,
}

/// The connection Windows uses to reach the Internet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub kind: ConnectionKind,
    /// The network's name: the SSID for Wi-Fi, a name like `Réseau 2` for Ethernet.
    pub name: String,
    pub access: Access,
}

/// The Wi-Fi network this PC is connected to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiConnection {
    pub ssid: String,
    /// Percentage, as the bars of the Wi-Fi icon show it.
    pub signal: u8,
}

/// A Wi-Fi network in range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    /// Percentage.
    pub signal: u8,
    /// Asks for a password or another credential.
    pub secured: bool,
    /// Windows has a profile for it: it was joined before.
    pub known: bool,
    pub connected: bool,
}
