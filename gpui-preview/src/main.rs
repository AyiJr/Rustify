mod media;
mod clock;
mod browser;
mod library;
use gpui::{canvas, img, div, prelude::*, px, relative, rgb, size, App, Application, Bounds, Context, SharedString, Window, WindowBounds, WindowOptions};
use media::{Command, State};
use std::{cell::Cell, rc::Rc, sync::mpsc::{self, Receiver, SyncSender, TryRecvError}, time::{Duration, Instant, SystemTime}};

const BG: u32 = 0x101113;
const PANEL: u32 = 0x181b1e;
const CARD: u32 = 0x22262b;
const TEXT: u32 = 0xf2f4f5;
const MUTED: u32 = 0xa3aab2;
const ACCENTS: [u32; 3] = [0x45dc99, 0xa99cf9, 0x75baff];
const TABS: [&str; 5] = ["Home", "Library", "Now playing", "Settings", "Spotify"];
const SPOTIFY_PAGE: usize = 4;

fn time_label(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, (seconds / 60) % 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn artwork(track: Option<&media::Track>, side: f32) -> impl IntoElement {
    let base = div().size(px(side)).flex_none().rounded_md().overflow_hidden().bg(rgb(CARD))
        .flex().items_center().justify_center();
    if let Some(image) = track.and_then(|t| t.artwork.clone()) {
        base.child(img(image).size_full())
    } else { base.child("♫") }
}

fn timeline_bar(id: &'static str, timeline: Option<clock::DisplayTimeline>, accent: u32, track: Option<&media::Track>, cx: &mut Context<Preview>) -> impl IntoElement {
    let (elapsed, total, fraction) = match timeline {
        Some(t) => (time_label(t.elapsed_ms / 1000), time_label(t.total_ms / 1000),
            (t.elapsed_ms as f32 / t.total_ms.max(1) as f32).clamp(0., 1.)),
        None => ("--:--".into(), "--:--".into(), 0.),
    };
    let seek = track.filter(|t| t.can_seek).cloned().zip(timeline);
    let bounds = Rc::new(Cell::new(None::<Bounds<gpui::Pixels>>));
    let captured = bounds.clone();
    let mut bar = div().id(id).relative().flex_1().min_w_0().h(px(16.)).flex().items_center()
        .child(div().w_full().h(px(4.)).rounded_md().bg(rgb(CARD))
            .child(div().w(relative(fraction)).h_full().rounded_md().bg(rgb(accent))))
        .child(canvas(move |b, _, _| captured.set(Some(b)), |_, _, _, _| {}).absolute().size_full());
    if let Some((expected, time)) = seek {
        bar = bar.cursor_pointer().on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
            if let Some(b) = bounds.get() {
                if b.size.width > px(0.) {
                    let fraction = ((e.position.x - b.origin.x) / b.size.width).clamp(0., 1.);
                    this.command(Command::Seek { expected: expected.clone(), elapsed_ms: (fraction as f64 * time.total_ms as f64).round() as u64 }, cx);
                }
            }
        }));
    }
    div().w_full().flex().items_center().gap_2().text_xs().text_color(rgb(MUTED))
        .child(elapsed).child(bar).child(total)
}

struct PendingPlay {
    path: String,
    started: Instant,
    response: Option<Receiver<String>>,
}

fn edit_field(value: &mut String, event: &gpui::KeyDownEvent, clipboard: Option<String>) {
    let key = &event.keystroke;
    if key.key == "backspace" { value.pop(); }
    else if key.key == "escape" { value.clear(); }
    else if key.modifiers.control && key.key == "v" {
        if let Some(text) = clipboard {
            let remaining = 160usize.saturating_sub(value.chars().count());
            value.extend(text.chars().filter(|c| !c.is_control()).take(remaining));
        }
    } else if !key.modifiers.control && !key.modifiers.platform && !key.modifiers.alt {
        let remaining = 160usize.saturating_sub(value.chars().count());
        if let Some(text) = &key.key_char { value.extend(text.chars().filter(|c| !c.is_control()).take(remaining)); }
        else if key.key == "space" && remaining > 0 { value.push(' '); }
        else if key.key.chars().count() == 1 && remaining > 0 { value.push_str(&key.key); }
    }
}

struct Preview { page: usize, accent: usize, state: State, tx: SyncSender<Command>, feedback: Option<String>, browser: Option<browser::Browser>, browser_error: Option<String>, browser_loading: Rc<Cell<bool>>, extension_snapshot: String, display_timeline: Option<clock::DisplayTimeline>, library: library::Snapshot, library_status: String, pending_capture: Option<(Receiver<String>, Instant)>, filter: String, filter_focus: gpui::FocusHandle, search_query: String, search_focus: gpui::FocusHandle, pending_play: Option<PendingPlay>, _resize: gpui::Subscription }
impl Preview {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let resize = cx.observe_window_bounds(window, |this, window, cx| { this.sync_browser(window); cx.notify(); });
        let browser_loading = Rc::new(Cell::new(false));
        let closing_guard = browser_loading.clone();
        window.on_window_should_close(cx, move |_, _| !closing_guard.get());
        let (tx, shared) = media::start();
        let executor = cx.background_executor().clone();
        let loading_guard = browser_loading.clone();
        cx.spawn(async move |weak, cx| {
            let mut clock = clock::Clock::default();
            loop {
                executor.timer(Duration::from_millis(250)).await;
                // Do not enter GPUI while WebView creation pumps native events.
                if loading_guard.get() { continue; }
                let Ok(state) = shared.lock().map(|s| s.clone()) else { break };
                let observation = state.attached.as_ref().and_then(|track| {
                    Some(clock::Observation {
                        identity: (track.source.clone(), track.title.clone(), track.artist.clone(), track.album.clone()),
                        timeline: track.timeline?, playing: track.playing,
                    })
                });
                let display = clock.update(observation, Instant::now(), SystemTime::now());
                if weak.update(cx, |this, cx| {
                    this.poll_capture(cx);
                    this.poll_play(cx);
                    let extension = this.browser.as_ref().map(|b| b.extension_status()).unwrap_or_default();
                    if this.state != state || this.extension_snapshot != extension || this.display_timeline != display {
                        if this.state != state { this.state = state; this.feedback = None; }
                        this.extension_snapshot = extension; this.display_timeline = display; cx.notify();
                    }
                }).is_err() { break; }
            }
        }).detach();
        Self { page: 0, accent: 0, state: State::default(), tx, feedback: None, browser: None, browser_error: None, browser_loading, extension_snapshot: String::new(), display_timeline: None, library: library::Snapshot::default(), library_status: "No snapshot yet. Open Spotify and capture the visible music links.".into(), pending_capture: None, filter: String::new(), filter_focus: cx.focus_handle(), search_query: String::new(), search_focus: cx.focus_handle(), pending_play: None, _resize: resize }
    }
    fn sync_browser(&mut self, window: &Window) {
        if let Some(browser) = self.browser.as_mut() {
            if let Err(e) = browser.sync(window, self.page == SPOTIFY_PAGE) {
                self.browser_error = Some(format!("WebView layout failed: {e}"));
                // Drop an unusable child rather than leave it covering native controls.
                self.browser = None;
                self.pending_play = None;
            }
        }
    }
    fn open_browser(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.browser.is_some() || self.browser_loading.get() { return; }
        self.browser_loading.set(true);
        self.browser_error = None;
        let loading = self.browser_loading.clone();
        // Wry's synchronous construction pumps the Windows message queue. Do
        // not run it inside a GPUI listener, defer_in, or entity update.
        cx.spawn_in(window, async move |weak, cx| {
            let snapshot = weak.update_in(cx, |_, window, _| browser::Parent::capture(window));
            let result = match snapshot {
                Ok(Ok(parent)) => {
                    eprintln!("[webview] starting outside GPUI state update");
                    browser::Browser::create(&parent).map_err(|e| e.to_string())
                }
                Ok(Err(e)) => Err(e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            eprintln!("[webview] startup task finished, success={}", result.is_ok());
            loading.set(false);
            // Reacquire GPUI only after construction has returned. Use the
            // current tab and window bounds, not the original click state.
            let _ = weak.update_in(cx, |this, window, cx| {
                match result {
                    Ok(browser) => { this.browser = Some(browser); this.browser_error = None; }
                    Err(e) => { this.browser_error = Some(format!("WebView startup failed: {e}")); }
                }
                this.sync_browser(window);
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    fn request_capture(&mut self, cx: &mut Context<Self>) {
        if self.pending_capture.is_some() { return; }
        let (tx, rx) = mpsc::channel();
        let result = self.browser.as_ref().ok_or_else(|| "Open Spotify first.".to_string())
            .and_then(|b| b.capture_visible(move |raw| { let _ = tx.send(raw); }).map_err(|e| e.to_string()));
        match result {
            Ok(()) => { self.pending_capture = Some((rx, Instant::now())); self.library_status = "Reading visible music links…".into(); }
            Err(e) => { self.library_status = e; }
        }
        cx.notify();
    }
    fn poll_capture(&mut self, cx: &mut Context<Self>) {
        let Some((rx, started)) = self.pending_capture.as_ref() else { return; };
        let result = match rx.try_recv() {
            Ok(raw) => library::decode(&raw),
            Err(TryRecvError::Empty) if started.elapsed() < Duration::from_secs(8) => return,
            _ => Err("Snapshot timed out or the page was closed. Try again.".into()),
        };
        self.pending_capture = None;
        match result {
            Ok(snapshot) => {
                let count = snapshot.library.len() + snapshot.page.len();
                self.library_status = if count == 0 { "No visible music links were found. Expand Your Library or open search results, then retry.".into() }
                    else { format!("Captured {} sidebar and {} page links. Open Library to view them.", snapshot.library.len(), snapshot.page.len()) };
                if count > 0 { self.library = snapshot; }
            }
            Err(e) => self.library_status = e,
        }
        cx.notify();
    }
    fn start_play(&mut self, path: String, window: &Window, cx: &mut Context<Self>) {
        if self.browser_loading.get() || self.pending_play.is_some() { return; }
        if !library::playable_path(&path) { return; }
        let Some(target) = library::item_url(&path) else { return; };
        let Some(b) = self.browser.as_ref() else {
            self.library_status = "Open Spotify and sign in first.".into(); cx.notify(); return;
        };
        self.pending_capture = None;
        match b.open_music_url(&target) {
            Ok(()) => {
                self.page = 1;
                self.sync_browser(window);
                if self.browser.is_some() {
                    self.pending_play = Some(PendingPlay { path, started: Instant::now(), response: None });
                    self.library_status = "Opening the item in the background…".into();
                }
            }
            Err(e) => self.library_status = format!("Could not open the item: {e}"),
        }
        cx.notify();
    }
    fn poll_play(&mut self, cx: &mut Context<Self>) {
        let Some(mut job) = self.pending_play.take() else { return; };
        // A missing callback is not retried: it might already have clicked Play.
        if let Some(rx) = job.response.take() {
            match rx.try_recv() {
                Ok(raw) => match library::play_result(&raw).as_deref() {
                    Ok("clicked") => { self.library_status = "Play requested. Check the live player; if playback did not start, use Open.".into(); cx.notify(); return; }
                    Ok("already-playing") => { self.library_status = "Spotify reports this item is playing.".into(); cx.notify(); return; }
                    Ok("waiting") => {},
                    _ => { self.library_status = "Could not verify the play request. Use Open to play manually.".into(); cx.notify(); return; }
                },
                Err(TryRecvError::Empty) if job.started.elapsed() < Duration::from_secs(12) => {
                    job.response = Some(rx); self.pending_play = Some(job); return;
                }
                _ => { self.library_status = "Play response unavailable. Use Open to check playback.".into(); cx.notify(); return; }
            }
        }
        if job.started.elapsed() >= Duration::from_secs(12) {
            self.library_status = "No matching Play button found. Use Open to play manually.".into(); cx.notify(); return;
        }
        let (tx, rx) = mpsc::channel();
        let result = self.browser.as_ref().ok_or_else(|| "Player closed.".to_string())
            .and_then(|b| b.request_page_play(&job.path, move |raw| { let _ = tx.send(raw); }).map_err(|e| e.to_string()));
        match result {
            Ok(()) => { job.response = Some(rx); self.pending_play = Some(job); }
            Err(e) => { self.library_status = format!("Play request failed: {e}. Use Open."); cx.notify(); }
        }
    }
    fn open_music(&mut self, target: String, window: &Window, cx: &mut Context<Self>) {
        if self.browser_loading.get() { return; }
        self.pending_play = None;
        let Some(b) = self.browser.as_ref() else {
            self.library_status = "Open the Spotify player before navigating to music.".into(); cx.notify(); return;
        };
        match b.open_music_url(&target) {
            Ok(()) => { self.page = SPOTIFY_PAGE; self.sync_browser(window); }
            Err(e) => self.library_status = format!("Could not open Spotify: {e}"),
        }
        cx.notify();
    }
    fn search_music(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(target) = library::search_url(&self.search_query) { self.open_music(target, window, cx); }
    }
    fn command(&mut self, command: Command, cx: &mut Context<Self>) {
        self.feedback = Some(match self.tx.try_send(command) { Ok(()) => "Request sent to media bridge…".into(), Err(e) => format!("Media bridge unavailable: {e}") });
        cx.notify();
    }
}
impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = ACCENTS[self.accent];
        let mut sidebar = div().w(px(browser::SIDEBAR)).flex_none().flex().flex_col().gap_2().p_4().bg(rgb(PANEL))
            .child(div().text_xl().text_color(rgb(accent)).child("Rustify"))
            .child(div().text_sm().text_color(rgb(MUTED)).mb_4().child("NATIVE / PHASE 3C FIX 1"));
        for (i, label) in TABS.iter().enumerate() {
            sidebar = sidebar.child(div().id(("nav", i)).p_3().rounded_md().cursor_pointer()
                .bg(rgb(if i == self.page { CARD } else { PANEL }))
                .text_color(rgb(if i == self.page { accent } else { MUTED }))
                .hover(|s| s.bg(rgb(CARD))).child(*label)
                .on_click(cx.listener(move |this, _, window, cx| { if i == SPOTIFY_PAGE { this.pending_play = None; } this.page = i; this.sync_browser(window); cx.notify(); })));
        }
        sidebar = sidebar.child(div().mt_4().text_sm().text_color(rgb(MUTED)).child(if self.state.attached.is_some() { "Media session connected" } else { "No media session attached" }));
        // Keep the snapshot action in the GPUI sidebar, outside the child HWND.
        if self.page == SPOTIFY_PAGE && self.browser.as_ref().is_some_and(|b| b.is_visible()) {
            let mut capture = div().id("capture-links").p_3().rounded_md().bg(rgb(CARD))
                .text_color(rgb(accent)).child(if self.pending_capture.is_some() { "Capturing…" } else { "Capture visible links" });
            if self.pending_capture.is_none() {
                capture = capture.cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.request_capture(cx)));
            }
            sidebar = sidebar.child(capture).child(div().text_xs().text_color(rgb(MUTED)).child(self.library_status.clone()));
        }
        let mut content = div().flex_1().min_w_0().min_h_0().flex().flex_col().gap_4().p_6()
            .child(div().text_sm().text_color(rgb(accent)).child("NATIVE WORKSPACE / EMBEDDED SPOTIFY"))
            .child(div().text_2xl().child(TABS[self.page]));
        match self.page {
            0 => {
                content = content.child(div().text_color(rgb(MUTED)).child("Open the Spotify tab and play a track, then return here to verify and attach its Windows media session."));
                if let Some(candidate) = self.state.candidate.clone() {
                    content = content.child(div().p_4().rounded_lg().bg(rgb(CARD)).flex().flex_col().gap_2()
                        .child(div().text_sm().text_color(rgb(accent)).child("CURRENT WINDOWS MEDIA SESSION"))
                        .child(div().text_xl().child(candidate.title.clone()))
                        .child(candidate.artist.clone())
                        .child(div().text_sm().text_color(rgb(MUTED)).child(candidate.source.clone()))
                        .child(div().id("attach").p_3().rounded_md().bg(rgb(accent)).text_color(rgb(BG)).cursor_pointer()
                            .child("Attach this session").on_click(cx.listener(move |this, _, _, cx| { this.command(Command::Attach(candidate.clone()), cx); }))));
                } else { content = content.child(div().p_4().bg(rgb(CARD)).rounded_md().child("No readable active media session detected.")); }
                if self.state.attached.is_some() {
                    content = content.child(div().id("detach").p_3().rounded_md().bg(rgb(CARD)).cursor_pointer().child("Disconnect session")
                        .on_click(cx.listener(|this, _, _, cx| { this.command(Command::Detach, cx); })));
                }
                content = content.child(div().text_sm().text_color(rgb(MUTED)).child("Close or pause unrelated media apps before attaching. The companion never switches its attached session automatically."));
            }
            1 => {
                content = content.child(div().text_sm().text_color(rgb(MUTED)).child("Local snapshot • visible links only • not a live account sync"));
                let field = div().id("library-filter").track_focus(&self.filter_focus).flex_1().min_w_0()
                    .p_3().rounded_md().bg(rgb(CARD)).cursor_pointer()
                    .text_color(rgb(if self.filter.is_empty() { MUTED } else { TEXT }))
                    .child(if self.filter.is_empty() { "Filter captured library…".to_owned() } else { self.filter.clone() })
                    .on_click(cx.listener(|this, _, window, _| window.focus(&this.filter_focus)))
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                        let key = &event.keystroke;
                        let clipboard = if key.modifiers.control && key.key == "v" { cx.read_from_clipboard().and_then(|item| item.text()).map(|text| text.to_string()) } else { None };
                        edit_field(&mut this.filter, event, clipboard);
                        cx.notify();
                    }));
                let search = div().id("catalog-search").track_focus(&self.search_focus).flex_1().min_w_0()
                    .p_3().rounded_md().bg(rgb(CARD)).cursor_pointer()
                    .text_color(rgb(if self.search_query.is_empty() { MUTED } else { TEXT }))
                    .child(if self.search_query.is_empty() { "Search Spotify catalog…".to_owned() } else { self.search_query.clone() })
                    .on_click(cx.listener(|this, _, window, _| window.focus(&this.search_focus)))
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        if key.key == "enter" { this.search_music(window, cx); return; }
                        let clipboard = if key.modifiers.control && key.key == "v" { cx.read_from_clipboard().and_then(|item| item.text()).map(|text| text.to_string()) } else { None };
                        edit_field(&mut this.search_query, event, clipboard);
                        cx.notify();
                    }));
                content = content.child(div().flex().items_center().gap_2().child(field)
                    .child(div().id("clear-filter").p_3().rounded_md().bg(rgb(CARD)).cursor_pointer().child("Clear filter")
                        .on_click(cx.listener(|this, _, _, cx| { this.filter.clear(); cx.notify(); }))));
                content = content.child(div().flex().items_center().gap_2().child(search)
                    .child(div().id("search-web").p_3().rounded_md().bg(rgb(accent)).text_color(rgb(BG)).cursor_pointer().child("Search Spotify")
                        .on_click(cx.listener(|this, _, window, cx| this.search_music(window, cx))))
                    .child(div().id("clear-search").p_3().rounded_md().bg(rgb(CARD)).cursor_pointer().child("Clear")
                        .on_click(cx.listener(|this, _, _, cx| { this.search_query.clear(); cx.notify(); }))));
                content = content.child(div().flex().items_center().gap_2()
                    .child(div().id("go-capture").p_2().rounded_md().bg(rgb(CARD)).cursor_pointer().child("Open Spotify to capture")
                        .on_click(cx.listener(|this, _, window, cx| { this.pending_play = None; this.page = SPOTIFY_PAGE; this.sync_browser(window); cx.notify(); })))
                    .child(div().id("clear-library").p_2().rounded_md().bg(rgb(CARD)).cursor_pointer().child("Clear snapshot")
                        .on_click(cx.listener(|this, _, _, cx| { this.pending_capture = None; this.pending_play = None; this.library = library::Snapshot::default(); this.library_status = "Snapshot cleared.".into(); cx.notify(); }))));
                content = content.child(div().text_sm().text_color(rgb(MUTED)).child(self.library_status.clone()));
                let mut rows = div().id("library-rows").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap_2();
                for (group, entries) in [("Sidebar / Your Library", &self.library.library), ("Visible page / Search results", &self.library.page)] {
                    let group_id = if group.starts_with("Sidebar") { 0usize } else { 1usize };
                    rows = rows.child(div().flex_none().text_color(rgb(accent)).child(group));
                    let mut shown = 0usize;
                    for (i, entry) in entries.iter().enumerate() {
                        if !library::matches(entry, &self.filter) { continue; }
                        let Some(target) = library::item_url(&entry.path) else { continue; };
                        shown += 1;
                        let id = group_id * 200 + i;
                        let mut row = div().id(("library-row", id)).flex_none().flex().items_center().gap_3().p_3().rounded_md().bg(rgb(CARD))
                            .child(div().size(px(36.)).flex_none().bg(rgb(PANEL)).rounded_md().flex().items_center().justify_center().child("♫"))
                            .child(div().flex_1().min_w_0().flex().flex_col().child(entry.title.clone()).child(div().text_sm().text_color(rgb(MUTED)).child(entry.kind)));
                        if library::playable_path(&entry.path) {
                            let path = entry.path.clone();
                            let mut play = div().id(("library-play", id)).px_3().py_2().rounded_md()
                                .bg(rgb(if self.pending_play.is_none() { accent } else { PANEL }))
                                .text_color(rgb(if self.pending_play.is_none() { BG } else { MUTED })).child("Play");
                            if self.pending_play.is_none() {
                                play = play.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| this.start_play(path.clone(), window, cx)));
                            }
                            row = row.child(play);
                        }
                        row = row.child(div().id(("library-open", id)).px_3().py_2().rounded_md().bg(rgb(PANEL)).cursor_pointer()
                            .text_sm().text_color(rgb(accent)).child("Open ↗")
                            .on_click(cx.listener(move |this, _, window, cx| this.open_music(target.clone(), window, cx))));
                        rows = rows.child(row);
                    }
                    if shown == 0 { rows = rows.child(div().text_sm().text_color(rgb(MUTED)).child("No matching links.")); }
                }
                content = content.child(rows);
            }
            2 => {
                if let Some(track) = &self.state.attached {
                    content = content.child(artwork(Some(track), 170.))
                        .child(div().text_xl().child(track.title.clone())).child(track.artist.clone())
                        .child(div().text_color(rgb(MUTED)).child(track.album.clone()))
                        .child(div().w_full().max_w(px(520.)).child(timeline_bar("detail-timeline", self.display_timeline, accent, Some(track), cx)))
                        .child(div().text_sm().text_color(rgb(MUTED)).child(if track.timeline.is_some() { if track.can_seek { "Click the timeline to seek. Position is synchronized with the media session." } else { "Live position (read only): this session does not allow seeking." } } else { "This media session does not expose a timeline." }))
                        .child(div().text_sm().text_color(rgb(MUTED)).child(track.source.clone()));
                } else { content = content.child(div().text_color(rgb(MUTED)).child("Attach a media session from Home first.")); }
            }
            3 => {
                content = content.child(div().text_color(rgb(MUTED)).child("Appearance / Accent color"))
                    .child(div().id("accent").w(px(220.)).p_3().rounded_md().bg(rgb(accent)).text_color(rgb(BG)).cursor_pointer()
                        .child("Cycle accent color").on_click(cx.listener(|this, _, _, cx| { this.accent = (this.accent + 1) % ACCENTS.len(); cx.notify(); })))
                    .child(div().text_sm().text_color(rgb(MUTED)).child("Phase 1 remains unchanged. The embedded browser uses a separate persistent profile; no token or password extraction."));
                content = content.child(div().text_sm().text_color(rgb(MUTED)).child(self.browser.as_ref().map(|b| b.extension_status()).unwrap_or_else(|| "Open Spotify first to check extension status.".into())))
                    .child(div().id("close-browser").p_3().rounded_md().bg(rgb(CARD)).cursor_pointer().child("Close embedded player")
                        .on_click(cx.listener(|this, _, _, cx| { if !this.browser_loading.get() { this.browser = None; this.pending_capture = None; this.pending_play = None; this.browser_error = None; this.command(Command::Detach, cx); cx.notify(); } })));
            }
            _ => {
                if self.browser.as_ref().is_some_and(|b| b.is_visible()) {
                    // Keep a native recovery toolbar outside the child HWND rectangle.
                    content = div().flex_1().min_w_0().flex().flex_col().bg(rgb(BG))
                        .child(div().h(px(browser::TOOLBAR)).flex_none().flex().items_center().gap_3().px_3().bg(rgb(PANEL))
                            .child(div().text_sm().text_color(rgb(accent)).child("Spotify / Embedded"))
                            .child(div().id("browser-home").p_2().rounded_md().bg(rgb(CARD)).cursor_pointer().child("Back to Spotify")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(browser) = &this.browser {
                                        if let Err(e) = browser.open_start() {
                                            this.browser_error = Some(format!("Navigation failed: {e}"));
                                            eprintln!("[webview] navigation request failed: {e}");
                                        }
                                    }
                                    cx.notify();
                                })))
                            .child(div().id("browser-close-toolbar").p_2().rounded_md().bg(rgb(CARD)).cursor_pointer().child("Close player")
                                .on_click(cx.listener(|_this, _, window, cx| {
                                    cx.defer_in(window, |this, _, cx| {
                                        this.browser = None;
                                        this.pending_capture = None;
                                        this.pending_play = None;
                                        this.browser_error = None;
                                        this.command(Command::Detach, cx);
                                        cx.notify();
                                    });
                                }))))
                        .child(div().flex_1().min_h_0());
                } else if self.browser.is_some() {
                    content = content.child("Enlarge the window to show the embedded player.");
                } else if self.browser_loading.get() {
                    content = content.child(div().text_color(rgb(MUTED)).child("Starting WebView2… Please allow initialization to finish before closing the window."));
                } else {
                    content = content.child(div().text_color(rgb(MUTED)).child("Open the official Spotify Web Player here. First launch may require a fresh login."))
                        .child(div().id("open-browser").p_3().rounded_md().bg(rgb(accent)).text_color(rgb(BG)).cursor_pointer().child("Open Spotify")
                            .on_click(cx.listener(|this, _, window, cx| { this.open_browser(window, cx); })));
                }
                if let Some(err) = &self.browser_error { content = content.child(div().text_sm().text_color(rgb(MUTED)).child(err.clone())); }
            }
        }
        if self.page != SPOTIFY_PAGE || !self.browser.as_ref().is_some_and(|b| b.is_visible()) {
            content = content.child(div().text_sm().text_color(rgb(MUTED)).child(self.feedback.clone().unwrap_or_else(|| self.state.message.clone())));
        }
        let t = self.state.attached.as_ref();
        let playing = t.is_some_and(|t| t.playing);
        let toggle = t.is_some_and(|t| t.can_toggle);
        let prev = t.is_some_and(|t| t.can_prev);
        let next = t.is_some_and(|t| t.can_next);
        let mut controls = div().flex().items_center().justify_center().gap_3();
        for (id, label, enabled, command, primary) in [("prev", "Prev", prev, Command::Previous, false), ("play", if playing { "Pause" } else { "Play" }, toggle, Command::Toggle, true), ("next", "Next", next, Command::Next, false)] {
            let mut btn = div().id(id).p_3().rounded_md().bg(rgb(if primary && enabled { accent } else { CARD }))
                .text_color(rgb(if primary && enabled { BG } else if enabled { TEXT } else { MUTED })).child(label);
            if enabled { btn = btn.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| { this.command(command.clone(), cx); })); }
            controls = controls.child(btn);
        }
        let player = div().h(px(browser::PLAYER)).flex_none().bg(rgb(PANEL)).flex().items_center().gap_4().px_4()
            .child(artwork(t, 48.))
            .child(div().w(px(190.)).min_w_0().flex().flex_col()
                .child(t.map(|x| x.title.clone()).unwrap_or_else(|| "Not connected".into()))
                .child(div().text_sm().text_color(rgb(MUTED)).child(t.map(|x| x.artist.clone()).unwrap_or_default())))
            .child(div().flex_1().min_w_0().flex().flex_col().items_center().justify_center().gap_1()
                .child(controls)
                .child(div().w_full().max_w(px(420.)).child(timeline_bar("footer-timeline", self.display_timeline, accent, t, cx))))
            .child(div().text_sm().text_color(rgb(MUTED)).child(if t.is_none() { "OFFLINE" } else if playing { "LIVE / Playing" } else { "LIVE / Not playing" }));
        div().size_full().flex().flex_col().bg(rgb(BG)).text_color(rgb(TEXT))
            .child(div().flex_1().min_h_0().flex().child(sidebar).child(content)).child(player)
    }
}
fn main() {
    // Must be set before GPUI initializes its Windows renderer.
    std::env::set_var("GPUI_DISABLE_DIRECT_COMPOSITION", "1");
    eprintln!("[startup] GPUI_DISABLE_DIRECT_COMPOSITION=1 (before GPUI initialization)");
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions { title: Some(SharedString::from("Rustify Native — GPUI Library")), ..Default::default() }),
            ..Default::default()
        }, |window, cx| cx.new(|cx| Preview::new(window, cx))).expect("Could not open the GPUI preview window");
        cx.activate(true);
    });
}
