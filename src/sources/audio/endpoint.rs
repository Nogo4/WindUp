//! The default output device: its volume and the sessions playing on it.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::mpsc::Sender;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl, IAudioSessionControl2,
    IAudioSessionEvents, IAudioSessionManager2, IAudioSessionNotification, IMMDeviceEnumerator,
    ISimpleAudioVolume, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoTaskMemFree, STGM_READ};
use windows::core::{Interface, PWSTR};

use super::callbacks::{SessionChanges, SessionCreated, VolumeChanges};
use super::{Command, percent};
use crate::model::{AudioDevice, AudioSession, Event, Volume, VolumeChange};
use crate::platform::process;
use crate::sources::queue;

struct Session {
    control: IAudioSessionControl,
    events: IAudioSessionEvents,
}

pub struct Endpoint {
    volume: IAudioEndpointVolume,
    volume_changes: IAudioEndpointVolumeCallback,
    manager: IAudioSessionManager2,
    session_created: IAudioSessionNotification,
    sessions: HashMap<String, Session>,
    commands: Sender<Command>,
}

impl Endpoint {
    /// Reports the device, its volume and its sessions, then follows their changes.
    /// `None` when there is no output device.
    pub fn attach(
        devices: &IMMDeviceEnumerator,
        commands: Sender<Command>,
    ) -> windows::core::Result<Option<Self>> {
        let Ok(device) = (unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole) }) else {
            queue::push([Event::AudioDevice(None)]);
            return Ok(None);
        };
        let id = unsafe { device.GetId() }.map(take_string)?;
        let name = unsafe {
            device
                .OpenPropertyStore(STGM_READ)?
                .GetValue(&PKEY_Device_FriendlyName)
        }
        .map(|name| name.to_string())
        .unwrap_or_default();
        queue::push([Event::AudioDevice(Some(AudioDevice { id, name }))]);

        let volume: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None)? };
        queue::push([Event::Volume(read_volume(&volume)?)]);
        let volume_changes: IAudioEndpointVolumeCallback = VolumeChanges.into();
        unsafe { volume.RegisterControlChangeNotify(&volume_changes)? };

        let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None)? };
        let session_created: IAudioSessionNotification = SessionCreated(commands.clone()).into();
        unsafe { manager.RegisterSessionNotification(&session_created)? };
        let mut endpoint = Self {
            volume,
            volume_changes,
            manager,
            session_created,
            sessions: HashMap::new(),
            commands,
        };
        endpoint.refresh_sessions()?;
        Ok(Some(endpoint))
    }

    /// Windows then reports the new volume, as it does for anyone else's change.
    pub fn change_volume(&self, change: VolumeChange) -> windows::core::Result<()> {
        let before = read_volume(&self.volume)?;
        let after = change.apply(before);
        unsafe {
            if after.level != before.level {
                let scalar = f32::from(after.level) / 100.0;
                self.volume
                    .SetMasterVolumeLevelScalar(scalar, std::ptr::null())?;
            }
            if after.muted != before.muted {
                self.volume.SetMute(after.muted, std::ptr::null())?;
            }
        }
        Ok(())
    }

    /// Starts following new sessions and forgets expired ones.
    ///
    /// Also what makes new sessions be announced at all: Windows only sends OnSessionCreated
    /// once the session list has been enumerated.
    pub fn refresh_sessions(&mut self) -> windows::core::Result<()> {
        let list = unsafe { self.manager.GetSessionEnumerator()? };
        let mut current = HashMap::new();
        for index in 0..unsafe { list.GetCount()? } {
            let control = unsafe { list.GetSession(index)? };
            if unsafe { control.GetState()? } == AudioSessionStateExpired {
                continue;
            }
            let details: IAudioSessionControl2 = control.cast()?;
            let id = unsafe { details.GetSessionInstanceIdentifier() }.map(take_string)?;
            if let Some(known) = self.sessions.remove(&id) {
                current.insert(id, known);
                continue;
            }
            let session = describe(id.clone(), &control, &details)?;
            queue::push([Event::AudioSession(session.clone())]);
            let events: IAudioSessionEvents = SessionChanges {
                session: Mutex::new(session),
                commands: self.commands.clone(),
            }
            .into();
            unsafe { control.RegisterAudioSessionNotification(&events)? };
            current.insert(id, Session { control, events });
        }
        // What is left was not listed anymore.
        for (id, gone) in std::mem::replace(&mut self.sessions, current) {
            unregister(&gone);
            queue::push([Event::AudioSessionEnded(id)]);
        }
        Ok(())
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        for (id, session) in self.sessions.drain() {
            unregister(&session);
            queue::push([Event::AudioSessionEnded(id)]);
        }
        unsafe {
            let _ = self
                .manager
                .UnregisterSessionNotification(&self.session_created);
            let _ = self
                .volume
                .UnregisterControlChangeNotify(&self.volume_changes);
        }
    }
}

fn read_volume(volume: &IAudioEndpointVolume) -> windows::core::Result<Volume> {
    Ok(Volume {
        level: percent(unsafe { volume.GetMasterVolumeLevelScalar()? }),
        muted: unsafe { volume.GetMute()? }.as_bool(),
    })
}

fn unregister(session: &Session) {
    let _ = unsafe {
        session
            .control
            .UnregisterAudioSessionNotification(&session.events)
    };
}

fn describe(
    id: String,
    control: &IAudioSessionControl,
    details: &IAudioSessionControl2,
) -> windows::core::Result<AudioSession> {
    let process = unsafe { details.GetProcessId() }.unwrap_or(0);
    let simple: ISimpleAudioVolume = control.cast()?;
    Ok(AudioSession {
        name: name(control, details, process),
        id,
        process,
        volume: Volume {
            level: percent(unsafe { simple.GetMasterVolume()? }),
            muted: unsafe { simple.GetMute()? }.as_bool(),
        },
        active: unsafe { control.GetState()? } == AudioSessionStateActive,
    })
}

/// What the Windows mixer shows: the name the application gave its session, or else its
/// executable. Names starting with `@` point into a resource file (system sounds) and are not
/// readable as such.
fn name(control: &IAudioSessionControl, details: &IAudioSessionControl2, process: u32) -> String {
    if unsafe { details.IsSystemSoundsSession() }.0 == 0 {
        return "System sounds".into();
    }
    let display = unsafe { control.GetDisplayName() }
        .map(take_string)
        .unwrap_or_default();
    if !display.is_empty() && !display.starts_with('@') {
        return display;
    }
    process::exe_name(process).unwrap_or_default()
}

/// Strings returned by audio interfaces are allocated by COM, and ours to free.
fn take_string(text: PWSTR) -> String {
    let string = unsafe { text.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(text.0 as *const _)) };
    string
}
