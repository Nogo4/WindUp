//! The media sessions Windows knows about, each followed through its change events.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::SystemTime;

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};

use super::matching::match_sessions;
use super::{Command, Part, duration, system_time};
use crate::model::{
    Event, Image, ImageStore, MediaCommand, MediaSession, MediaSessionId, PlaybackStatus, Timeline,
};
use crate::sources::queue;
use crate::sources::winrt::forward;

/// Covers are a few dozen KB: anything far bigger is not worth holding.
const MAX_COVER_BYTES: u64 = 16 * 1024 * 1024;

struct Player {
    session: Session,
    /// The registration tokens of the properties, playback and timeline handlers.
    tokens: [i64; 3],
    info: MediaSession,
}

pub struct Players {
    manager: Manager,
    /// The registration tokens of the sessions and current session handlers.
    tokens: [i64; 2],
    players: HashMap<MediaSessionId, Player>,
    current: Option<MediaSessionId>,
    next_id: u64,
    images: ImageStore,
    commands: Sender<Command>,
}

impl Players {
    /// Reports the current sessions, then follows their changes.
    pub fn attach(images: ImageStore, commands: Sender<Command>) -> windows::core::Result<Self> {
        let manager = Manager::RequestAsync()?.join()?;
        let tokens = [
            manager.SessionsChanged(&forward(&commands, || Command::SessionsChanged))?,
            manager.CurrentSessionChanged(&forward(&commands, || Command::CurrentChanged))?,
        ];
        let mut players = Self {
            manager,
            tokens,
            players: HashMap::new(),
            current: None,
            next_id: 0,
            images,
            commands,
        };
        players.refresh_sessions()?;
        Ok(players)
    }

    /// Windows only says that the list changed: compare it with the known players.
    pub fn refresh_sessions(&mut self) -> windows::core::Result<()> {
        let mut listed = Vec::new();
        for session in self.manager.GetSessions()? {
            listed.push((session.SourceAppUserModelId()?.to_string(), session));
        }
        let mut known: Vec<(MediaSessionId, &str)> = self
            .players
            .iter()
            .map(|(id, player)| (*id, player.info.app.as_str()))
            .collect();
        known.sort_by_key(|(id, _)| id.0);
        let apps: Vec<&str> = listed.iter().map(|(app, _)| app.as_str()).collect();
        let matching = match_sessions(&known, &apps);

        for id in matching.ended {
            if let Some(player) = self.players.remove(&id) {
                self.forget(player);
            }
            queue::push([Event::MediaSessionEnded(id)]);
        }
        for (id, index) in matching.kept {
            if let Err(e) = self.rebind(id, listed[index].1.clone()) {
                log::warn!("media session {}: {e}", listed[index].0);
            }
        }
        for index in matching.added {
            if let Err(e) = self.follow(listed[index].1.clone()) {
                log::warn!("media session {}: {e}", listed[index].0);
            }
        }
        // The current session may have been one that just ended.
        let app = self.current_app();
        self.set_current(app);
        Ok(())
    }

    pub fn refresh_current(&mut self) -> windows::core::Result<()> {
        let app = self.current_app();
        // The current session can change before the list does.
        if let Some(app) = &app
            && self.find(app).is_none()
        {
            return self.refresh_sessions();
        }
        self.set_current(app);
        Ok(())
    }

    /// GetCurrentSession hands out another COM object than GetSessions for the same session:
    /// only the application id can tell which one it is.
    fn current_app(&self) -> Option<String> {
        self.manager
            .GetCurrentSession()
            .and_then(|session| session.SourceAppUserModelId())
            .map(|app| app.to_string())
            .ok()
    }

    fn set_current(&mut self, app: Option<String>) {
        let current = app.and_then(|app| self.find(&app));
        if current != self.current {
            self.current = current;
            queue::push([Event::MediaCurrent(current)]);
        }
    }

    /// When an application has several sessions, the oldest one is picked.
    fn find(&self, app: &str) -> Option<MediaSessionId> {
        self.players
            .iter()
            .filter(|(_, player)| player.info.app == app)
            .map(|(id, _)| *id)
            .min_by_key(|id| id.0)
    }

    pub fn update(&mut self, id: MediaSessionId, part: Part) -> windows::core::Result<()> {
        // Changes can still arrive for a session that just ended.
        let Some(player) = self.players.get_mut(&id) else {
            return Ok(());
        };
        let before = player.info.clone();
        match part {
            Part::Properties => read_properties(&player.session, &mut player.info, &self.images)?,
            Part::Playback => player.info.status = read_status(&player.session)?,
            Part::Timeline => player.info.timeline = read_timeline(&player.session)?,
        }
        if player.info != before {
            queue::push([Event::MediaSession(player.info.clone())]);
        }
        Ok(())
    }

    /// Asks the current player. What changes comes back through its events.
    pub fn control(&self, command: MediaCommand) -> windows::core::Result<()> {
        let Some(player) = self.current.and_then(|id| self.players.get(&id)) else {
            log::debug!("{command:?}: no media player");
            return Ok(());
        };
        let session = &player.session;
        let asked = match command {
            MediaCommand::PlayPause => session.TryTogglePlayPauseAsync()?,
            MediaCommand::Next => session.TrySkipNextAsync()?,
            MediaCommand::Previous => session.TrySkipPreviousAsync()?,
            MediaCommand::Stop => session.TryStopAsync()?,
            MediaCommand::SeekBy(_) | MediaCommand::SeekTo(_) => {
                let target = player.info.timeline.and_then(|timeline| {
                    timeline.seek(command, SystemTime::now(), player.info.status)
                });
                let Some(target) = target else {
                    log::debug!(
                        "{command:?}: {} does not tell its position",
                        player.info.app
                    );
                    return Ok(());
                };
                // Our positions count from the start of the track, which need not be 0.
                let start = session.GetTimelineProperties()?.StartTime()?.Duration;
                let ticks = i64::try_from(target.as_nanos() / 100).unwrap_or(i64::MAX);
                session.TryChangePlaybackPositionAsync(start.saturating_add(ticks))?
            }
        };
        if !asked.join()? {
            log::warn!("{} refused {command:?}", player.info.app);
        }
        Ok(())
    }

    fn follow(&mut self, session: Session) -> windows::core::Result<()> {
        let id = MediaSessionId(self.next_id);
        self.next_id += 1;
        let mut info = MediaSession {
            id,
            app: session.SourceAppUserModelId()?.to_string(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            status: read_status(&session)?,
            timeline: read_timeline(&session)?,
            cover: None,
        };
        read_properties(&session, &mut info, &self.images)?;
        let tokens = self.subscribe(&session, id)?;
        queue::push([Event::MediaSession(info.clone())]);
        self.players.insert(
            id,
            Player {
                session,
                tokens,
                info,
            },
        );
        Ok(())
    }

    /// Moves a known player to the object of the new listing: the old one may stop reporting
    /// changes. Anything missed in between is read again.
    fn rebind(&mut self, id: MediaSessionId, session: Session) -> windows::core::Result<()> {
        let tokens = self.subscribe(&session, id)?;
        if let Some(player) = self.players.get_mut(&id) {
            unsubscribe(&player.session, player.tokens);
            player.session = session;
            player.tokens = tokens;
        }
        for part in [Part::Properties, Part::Playback, Part::Timeline] {
            self.update(id, part)?;
        }
        Ok(())
    }

    fn subscribe(&self, session: &Session, id: MediaSessionId) -> windows::core::Result<[i64; 3]> {
        Ok([
            session.MediaPropertiesChanged(&changed(&self.commands, id, Part::Properties))?,
            session.PlaybackInfoChanged(&changed(&self.commands, id, Part::Playback))?,
            session.TimelinePropertiesChanged(&changed(&self.commands, id, Part::Timeline))?,
        ])
    }

    fn forget(&self, player: Player) {
        unsubscribe(&player.session, player.tokens);
        if let Some(cover) = player.info.cover {
            self.images.release(cover);
        }
    }
}

fn unsubscribe(session: &Session, [properties, playback, timeline]: [i64; 3]) {
    let _ = session.RemoveMediaPropertiesChanged(properties);
    let _ = session.RemovePlaybackInfoChanged(playback);
    let _ = session.RemoveTimelinePropertiesChanged(timeline);
}

impl Drop for Players {
    fn drop(&mut self) {
        for (_, player) in std::mem::take(&mut self.players) {
            self.forget(player);
        }
        let _ = self.manager.RemoveSessionsChanged(self.tokens[0]);
        let _ = self.manager.RemoveCurrentSessionChanged(self.tokens[1]);
    }
}

fn changed<A: windows::core::RuntimeType + 'static>(
    commands: &Sender<Command>,
    id: MediaSessionId,
    part: Part,
) -> TypedEventHandler<Session, A> {
    forward(commands, move || Command::Changed(id, part))
}

fn read_properties(
    session: &Session,
    info: &mut MediaSession,
    images: &ImageStore,
) -> windows::core::Result<()> {
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    info.title = properties.Title()?.to_string();
    info.artist = properties.Artist()?.to_string();
    info.album = properties.AlbumTitle()?.to_string();
    // Players often send the new title first and its cover in a second change: a missing or
    // unreadable cover only means none for now.
    let cover = properties
        .Thumbnail()
        .and_then(|thumbnail| read_image(&thumbnail))
        .inspect_err(|e| log::debug!("media cover of {}: {e}", info.app))
        .ok()
        .map(|image| images.add(image));
    // Added before the old one is released, so an unchanged cover keeps its id.
    if let Some(old) = std::mem::replace(&mut info.cover, cover) {
        images.release(old);
    }
    Ok(())
}

fn read_image(reference: &IRandomAccessStreamReference) -> windows::core::Result<Image> {
    let stream = reference.OpenReadAsync()?.join()?;
    let format = stream
        .ContentType()
        .map(|t| t.to_string())
        .unwrap_or_default();
    let size = stream.Size()?.min(MAX_COVER_BYTES) as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let loaded = reader.LoadAsync(size)?.join()?;
    let mut bytes = vec![0; loaded as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(Image {
        bytes: bytes.into(),
        format,
    })
}

fn read_status(session: &Session) -> windows::core::Result<PlaybackStatus> {
    Ok(match session.GetPlaybackInfo()?.PlaybackStatus()? {
        Status::Playing => PlaybackStatus::Playing,
        Status::Paused => PlaybackStatus::Paused,
        Status::Changing => PlaybackStatus::Changing,
        // Closed and Opened: a player with nothing loaded.
        _ => PlaybackStatus::Stopped,
    })
}

fn read_timeline(session: &Session) -> windows::core::Result<Option<Timeline>> {
    let timeline = session.GetTimelineProperties()?;
    let start = timeline.StartTime()?.Duration;
    let length = duration(timeline.EndTime()?.Duration - start);
    if length.is_zero() {
        return Ok(None);
    }
    Ok(Some(Timeline {
        position: duration(timeline.Position()?.Duration - start),
        length,
        updated: system_time(timeline.LastUpdatedTime()?.UniversalTime),
    }))
}
