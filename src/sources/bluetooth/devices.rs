//! The paired devices and whether they are connected.

use std::collections::HashMap;
use std::sync::mpsc::Sender;

use windows::Devices::Bluetooth::{
    BluetoothConnectionStatus, BluetoothDevice as ClassicDevice, BluetoothLEDevice,
};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher};
use windows::Foundation::TypedEventHandler;
use windows::core::{HSTRING, IInspectable, RuntimeType};

use super::{Command, Transport, kind};
use crate::model::{BluetoothDevice, BluetoothDeviceId, Event};
use crate::sources::queue;
use crate::sources::winrt::forward;

enum Handle {
    Classic(ClassicDevice),
    LowEnergy(BluetoothLEDevice),
}

impl Handle {
    fn open(id: &str, transport: Transport) -> windows::core::Result<Self> {
        let id = HSTRING::from(id);
        Ok(match transport {
            Transport::Classic => Self::Classic(ClassicDevice::FromIdAsync(&id)?.join()?),
            Transport::LowEnergy => Self::LowEnergy(BluetoothLEDevice::FromIdAsync(&id)?.join()?),
        })
    }

    /// Everything but the id, which WindUp gives.
    fn read(&self, id: BluetoothDeviceId) -> windows::core::Result<BluetoothDevice> {
        let (address, name, kind, status) = match self {
            Self::Classic(device) => (
                device.BluetoothAddress()?,
                device.Name()?,
                kind::from_class(device.ClassOfDevice()?.RawValue()?),
                device.ConnectionStatus()?,
            ),
            Self::LowEnergy(device) => (
                device.BluetoothAddress()?,
                device.Name()?,
                kind::from_appearance(device.Appearance()?.RawValue()?),
                device.ConnectionStatus()?,
            ),
        };
        Ok(BluetoothDevice {
            id,
            address,
            name: name.to_string(),
            kind,
            connected: status == BluetoothConnectionStatus::Connected,
        })
    }

    /// The connection and name handlers.
    fn subscribe(&self, commands: &Sender<Command>, id: &str) -> windows::core::Result<[i64; 2]> {
        Ok(match self {
            Self::Classic(device) => [
                device.ConnectionStatusChanged(&changed(commands, id))?,
                device.NameChanged(&changed(commands, id))?,
            ],
            Self::LowEnergy(device) => [
                device.ConnectionStatusChanged(&changed(commands, id))?,
                device.NameChanged(&changed(commands, id))?,
            ],
        })
    }

    fn unsubscribe(&self, [connection, name]: [i64; 2]) {
        match self {
            Self::Classic(device) => {
                let _ = device.RemoveConnectionStatusChanged(connection);
                let _ = device.RemoveNameChanged(name);
            }
            Self::LowEnergy(device) => {
                let _ = device.RemoveConnectionStatusChanged(connection);
                let _ = device.RemoveNameChanged(name);
            }
        }
    }
}

fn changed<S: RuntimeType + 'static>(
    commands: &Sender<Command>,
    id: &str,
) -> TypedEventHandler<S, IInspectable> {
    let id = id.to_owned();
    forward(commands, move || Command::DeviceChanged(id.clone()))
}

struct Tracked {
    handle: Handle,
    tokens: [i64; 2],
    info: BluetoothDevice,
}

struct Watcher {
    watcher: DeviceWatcher,
    /// The added, removed and updated handlers.
    tokens: [i64; 3],
}

pub struct Devices {
    watchers: Vec<Watcher>,
    /// By Windows' device id.
    devices: HashMap<String, Tracked>,
    next_id: u64,
    commands: Sender<Command>,
}

impl Devices {
    /// The watchers first report every paired device, then the pairings made or removed.
    pub fn attach(commands: Sender<Command>) -> windows::core::Result<Self> {
        let watchers = vec![
            watch(
                &ClassicDevice::GetDeviceSelectorFromPairingState(true)?,
                Transport::Classic,
                &commands,
            )?,
            watch(
                &BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?,
                Transport::LowEnergy,
                &commands,
            )?,
        ];
        Ok(Self {
            watchers,
            devices: HashMap::new(),
            next_id: 0,
            commands,
        })
    }

    pub fn add(&mut self, key: String, transport: Transport) -> windows::core::Result<()> {
        if self.devices.contains_key(&key) {
            return Ok(());
        }
        let handle = Handle::open(&key, transport)?;
        let id = BluetoothDeviceId(self.next_id);
        self.next_id += 1;
        let info = handle.read(id)?;
        let tokens = handle.subscribe(&self.commands, &key)?;
        queue::push([Event::BluetoothDevice(info.clone())]);
        self.devices.insert(
            key,
            Tracked {
                handle,
                tokens,
                info,
            },
        );
        Ok(())
    }

    pub fn remove(&mut self, key: &str) {
        if let Some(device) = self.devices.remove(key) {
            device.handle.unsubscribe(device.tokens);
            queue::push([Event::BluetoothDeviceRemoved(device.info.id)]);
        }
    }

    pub fn update(&mut self, key: &str) -> windows::core::Result<()> {
        // Changes can still arrive for a device that was just unpaired.
        let Some(device) = self.devices.get_mut(key) else {
            return Ok(());
        };
        let info = device.handle.read(device.info.id)?;
        if info != device.info {
            device.info = info.clone();
            queue::push([Event::BluetoothDevice(info)]);
        }
        Ok(())
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        for Watcher { watcher, tokens } in &self.watchers {
            let _ = watcher.Stop();
            let [added, removed, updated] = *tokens;
            let _ = watcher.RemoveAdded(added);
            let _ = watcher.RemoveRemoved(removed);
            let _ = watcher.RemoveUpdated(updated);
        }
        for (_, device) in self.devices.drain() {
            device.handle.unsubscribe(device.tokens);
        }
    }
}

fn watch(
    selector: &HSTRING,
    transport: Transport,
    commands: &Sender<Command>,
) -> windows::core::Result<Watcher> {
    let watcher = DeviceInformation::CreateWatcherAqsFilter(selector)?;
    let added = {
        let commands = commands.clone();
        TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(move |_, info| {
            if let Some(info) = info.as_ref() {
                let _ = commands.send(Command::DeviceAdded(info.Id()?.to_string(), transport));
            }
            Ok(())
        })
    };
    let removed = {
        let commands = commands.clone();
        TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, update| {
            if let Some(update) = update.as_ref() {
                let _ = commands.send(Command::DeviceRemoved(update.Id()?.to_string()));
            }
            Ok(())
        })
    };
    let tokens = [
        watcher.Added(&added)?,
        watcher.Removed(&removed)?,
        // Not needed (the device objects report their own changes), but without an Updated
        // handler the watcher stops reporting.
        watcher.Updated(
            &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(|_, _| Ok(())),
        )?,
    ];
    watcher.Start()?;
    Ok(Watcher { watcher, tokens })
}
