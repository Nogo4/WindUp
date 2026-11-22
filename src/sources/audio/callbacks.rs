//! The COM objects Windows calls back. They run on threads of the audio service's own, so they
//! only push events or hand work to the audio thread: the documentation forbids most audio
//! calls from inside these callbacks, which could deadlock.

use std::sync::Mutex;
use std::sync::mpsc::Sender;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, AudioSessionDisconnectReason, AudioSessionState,
    AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE, EDataFlow, ERole,
    IAudioSessionControl, IAudioSessionEvents, IAudioSessionEvents_Impl, IAudioSessionNotification,
    IAudioSessionNotification_Impl, IMMNotificationClient, IMMNotificationClient_Impl, eConsole,
    eRender,
};
use windows::core::{BOOL, GUID, PCWSTR, Ref, implement};

use super::{Command, percent};
use crate::model::{AudioSession, Event, Volume};
use crate::sources::queue;

#[implement(IMMNotificationClient)]
pub struct DeviceNotifications(pub Sender<Command>);

impl IMMNotificationClient_Impl for DeviceNotifications_Impl {
    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        // Called once per role (console, multimedia, communications) and per direction: the
        // console output is the one the volume icon of the taskbar follows.
        if flow == eRender && role == eConsole {
            let _ = self.0.send(Command::DefaultDeviceChanged);
        }
        Ok(())
    }

    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

#[implement(IAudioEndpointVolumeCallback)]
pub struct VolumeChanges;

impl IAudioEndpointVolumeCallback_Impl for VolumeChanges_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        // SAFETY: Windows passes a valid notification for the duration of the call.
        if let Some(data) = unsafe { data.as_ref() } {
            queue::push([Event::Volume(Volume {
                level: percent(data.fMasterVolume),
                muted: data.bMuted.as_bool(),
            })]);
        }
        Ok(())
    }
}

#[implement(IAudioSessionNotification)]
pub struct SessionCreated(pub Sender<Command>);

impl IAudioSessionNotification_Impl for SessionCreated_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> windows::core::Result<()> {
        let _ = self.0.send(Command::RefreshSessions);
        Ok(())
    }
}

/// Follows one session, keeping its last known values to report it whole on each change.
#[implement(IAudioSessionEvents)]
pub struct SessionChanges {
    pub session: Mutex<AudioSession>,
    pub commands: Sender<Command>,
}

impl SessionChanges_Impl {
    fn update(&self, change: impl FnOnce(&mut AudioSession)) {
        let session = {
            let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
            change(&mut session);
            session.clone()
        };
        queue::push([Event::AudioSession(session)]);
    }
}

impl IAudioSessionEvents_Impl for SessionChanges_Impl {
    fn OnSimpleVolumeChanged(
        &self,
        volume: f32,
        muted: BOOL,
        _: *const GUID,
    ) -> windows::core::Result<()> {
        self.update(|session| {
            session.volume = Volume {
                level: percent(volume),
                muted: muted.as_bool(),
            }
        });
        Ok(())
    }

    fn OnStateChanged(&self, state: AudioSessionState) -> windows::core::Result<()> {
        // The end of a session is reported by the audio thread's refresh, the only place that
        // also forgets it.
        if state == AudioSessionStateExpired {
            let _ = self.commands.send(Command::RefreshSessions);
        } else {
            self.update(|session| session.active = state == AudioSessionStateActive);
        }
        Ok(())
    }

    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> windows::core::Result<()> {
        let _ = self.commands.send(Command::RefreshSessions);
        Ok(())
    }

    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnChannelVolumeChanged(
        &self,
        _: u32,
        _: *const f32,
        _: u32,
        _: *const GUID,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
}
