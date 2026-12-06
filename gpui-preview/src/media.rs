use std::{sync::{mpsc::{self, Receiver, RecvTimeoutError, SyncSender}, Arc, Mutex}, thread, time::Duration};
use windows::{core::Result, Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status}, Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED}};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Track {
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub timeline: Option<Timeline>,
    pub can_toggle: bool,
    pub can_next: bool,
    pub can_prev: bool,
}
// Preserve source precision and UTC timestamp for the native display clock.
use crate::clock::Timeline;
fn timeline(session: &Session, rate_milli: u32) -> Option<Timeline> {
    let t = session.GetTimelineProperties().ok()?;
    let start = t.StartTime().ok()?.Duration;
    let end = t.EndTime().ok()?.Duration;
    let pos = t.Position().ok()?.Duration;
    let duration = end.checked_sub(start)?;
    if duration < 10_000_000 { return None; }
    let elapsed = pos.saturating_sub(start).clamp(0, duration);
    Some(Timeline {
        position_ms: (elapsed / 10_000) as u64,
        duration_ms: (duration / 10_000) as u64,
        updated_ticks: t.LastUpdatedTime().ok().map(|value| value.UniversalTime),
        rate_milli,
    })
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub candidate: Option<Track>,
    pub attached: Option<Track>,
    pub message: String,
    pub revision: u64,
}
impl Default for State {
    fn default() -> Self { Self { candidate: None, attached: None, message: "Looking for Windows media sessions…".into(), revision: 0 } }
}
#[derive(Clone, Debug)]
pub enum Command { Attach(Track), Detach, Toggle, Next, Previous }
pub type Shared = Arc<Mutex<State>>;

pub fn start() -> (SyncSender<Command>, Shared) {
    let (tx, rx) = mpsc::sync_channel(8);
    let shared = Arc::new(Mutex::new(State::default()));
    let output = shared.clone();
    thread::spawn(move || {
        if let Err(e) = run(rx, &output) {
            if let Ok(mut s) = output.lock() { *s = State { message: format!("Windows media bridge failed: {e}"), ..State::default() }; }
        }
    });
    (tx, shared)
}
struct Apartment;
impl Apartment {
    fn init() -> Result<Self> { unsafe { RoInitialize(RO_INIT_MULTITHREADED)?; } Ok(Self) }
}
impl Drop for Apartment { fn drop(&mut self) { unsafe { RoUninitialize(); } } }
fn read(session: &Session) -> Result<Track> {
    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    let playback = session.GetPlaybackInfo()?;
    let controls = playback.Controls()?;
    let rate = playback.PlaybackRate().ok().and_then(|r| r.Value().ok())
        .filter(|r| r.is_finite() && *r > 0.0 && *r <= 16.0).unwrap_or(1.0);
    Ok(Track {
        source: session.SourceAppUserModelId()?.to_string_lossy(),
        title: props.Title()?.to_string_lossy(), artist: props.Artist()?.to_string_lossy(), album: props.AlbumTitle()?.to_string_lossy(),
        playing: playback.PlaybackStatus()? == Status::Playing,
        timeline: timeline(session, (rate * 1000.0).round() as u32),
        can_toggle: controls.IsPlayPauseToggleEnabled().unwrap_or(false),
        can_next: controls.IsNextEnabled().unwrap_or(false),
        can_prev: controls.IsPreviousEnabled().unwrap_or(false),
    })
}
fn current(manager: &Manager) -> Option<(Session, Track)> {
    let session = manager.GetCurrentSession().ok()?;
    let track = read(&session).ok()?;
    Some((session, track))
}
fn run(rx: Receiver<Command>, output: &Shared) -> Result<()> {
    let _apartment = Apartment::init()?;
    let manager = Manager::RequestAsync()?.join()?;
    let mut selected: Option<Session> = None;
    let mut revision = 0_u64;
    let mut message = String::from("Play a song in the embedded Spotify tab, then attach the matching session.");
    loop {
        let candidate = current(&manager).map(|(_, track)| track);
        let attached = selected.as_ref().and_then(|session| read(session).ok());
        if selected.is_some() && attached.is_none() {
            selected = None;
            message = "Session unavailable; attach again when playback resumes.".into();
        }
        if let Ok(mut state) = output.lock() {
            *state = State { candidate, attached, message: message.clone(), revision };
        }
        let command = match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(c) => c, Err(RecvTimeoutError::Timeout) => continue, Err(RecvTimeoutError::Disconnected) => break,
        };
        revision = revision.wrapping_add(1);
        match command {
            Command::Attach(expected) => {
                if let Some((session, actual)) = current(&manager) {
                    if actual.source == expected.source && actual.title == expected.title && actual.artist == expected.artist {
                        selected = Some(session);
                        message = "Connected to the selected Windows media session.".into();
                    } else { message = "Active media changed. Check the new source and attach again.".into(); }
                } else { message = "No active media session available.".into(); }
            }
            Command::Detach => { selected = None; message = "Disconnected. Playback is unchanged.".into(); }
            action => {
                if let Some(session) = selected.as_ref() {
                    let result = (|| -> Result<Option<bool>> {
                        let state = read(session)?;
                        Ok(match action {
                            Command::Toggle if state.can_toggle => Some(session.TryTogglePlayPauseAsync()?.join()?),
                            Command::Next if state.can_next => Some(session.TrySkipNextAsync()?.join()?),
                            Command::Previous if state.can_prev => Some(session.TrySkipPreviousAsync()?.join()?),
                            _ => None,
                        })
                    })();
                    message = match result {
                        Ok(Some(true)) => "Media command accepted.".into(),
                        Ok(Some(false)) => "Media player declined that command.".into(),
                        Ok(None) => "That control is unavailable in the media player.".into(),
                        Err(e) => format!("Media command failed: {e}"),
                    };
                } else { message = "Attach a media session first.".into(); }
            }
        }
    }
    Ok(())
}
