//! The network connection (connected or not, Wi-Fi or Ethernet...) through WinRT
//! `NetworkInformation`.
//!
//! Windows calls the handler on its thread pool. Reading the connection is a plain synchronous
//! call, so the handler reads and pushes the event itself: no thread of our own is needed.

use std::sync::{Arc, Mutex};

use windows::Networking::Connectivity::{
    ConnectionProfile, NetworkConnectivityLevel as Level, NetworkInformation,
    NetworkStatusChangedEventHandler,
};

use crate::model::{Access, Connection, ConnectionKind, Event};
use crate::sources::queue;

/// The IANA interface type of Ethernet adapters.
const IANA_ETHERNET: u32 = 6;

pub struct NetworkStatus {
    token: i64,
}

impl NetworkStatus {
    pub fn start() -> windows::core::Result<Self> {
        // `None` until the first report, so that "disconnected" is reported at startup too.
        let last: Arc<Mutex<Option<Option<Connection>>>> = Arc::default();
        report(&last);
        let handler = NetworkStatusChangedEventHandler::new(move |_| {
            report(&last);
            Ok(())
        });
        let token = NetworkInformation::NetworkStatusChanged(&handler)?;
        Ok(Self { token })
    }
}

impl Drop for NetworkStatus {
    fn drop(&mut self) {
        let _ = NetworkInformation::RemoveNetworkStatusChanged(self.token);
    }
}

/// Windows raises the event in bursts (one per adapter, per address change...), sometimes on
/// several threads at once: the lock keeps the reports in order, and only changes go out.
fn report(last: &Mutex<Option<Option<Connection>>>) {
    let mut last = last.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let connection = read_connection();
    if last.as_ref() != Some(&connection) {
        *last = Some(connection.clone());
        queue::push([Event::NetworkConnection(connection)]);
    }
}

/// `None` when disconnected: Windows then has no Internet profile at all.
fn read_connection() -> Option<Connection> {
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let access = match profile.GetNetworkConnectivityLevel().ok()? {
        Level::LocalAccess => Access::Local,
        Level::ConstrainedInternetAccess => Access::Limited,
        Level::InternetAccess => Access::Internet,
        _ => return None,
    };
    Some(Connection {
        kind: kind(&profile),
        name: profile
            .ProfileName()
            .map(|name| name.to_string())
            .unwrap_or_default(),
        access,
    })
}

fn kind(profile: &ConnectionProfile) -> ConnectionKind {
    if profile.IsWlanConnectionProfile().unwrap_or(false) {
        ConnectionKind::WiFi
    } else if profile.IsWwanConnectionProfile().unwrap_or(false) {
        ConnectionKind::Cellular
    } else if profile
        .NetworkAdapter()
        .and_then(|adapter| adapter.IanaInterfaceType())
        .is_ok_and(|iana| iana == IANA_ETHERNET)
    {
        ConnectionKind::Ethernet
    } else {
        ConnectionKind::Other
    }
}
