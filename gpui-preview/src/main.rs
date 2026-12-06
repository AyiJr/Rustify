mod media;
mod clock;
mod browser;
use gpui::{canvas, img, div, prelude::*, px, relative, rgb, size, App, Application, Bounds, Context, SharedString, Window, WindowBounds, WindowOptions};
use media::{Command, State};
use std::{cell::Cell, rc::Rc, sync::mpsc::SyncSender, time::{Duration, Instant, SystemTime}};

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

struct Preview { page: usize, accent: usize, state: State, tx: SyncSender<Command>, feedback: Option<String>, browser: Option<browser::Browser>, browser_error: Option<String>, browser_loading: Rc<Cell<bool>>, extension_snapshot: String, display_timeline: Option<clock::DisplayTimeline>, _resize: gpui::Subscription }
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
                    let extension = this.browser.as_ref().map(|b| b.extension_status()).unwrap_or_default();
                    if this.state != state || this.extension_snapshot != extension || this.display_timeline != display {
                        if this.state != state { this.state = state; this.feedback = None; }
                        this.extension_snapshot = extension; this.display_timeline = display; cx.notify();
                    }
                }).is_err() { break; }
            }
        }).detach();
        Self { page: 0, accent: 0, state: State::default(), tx, feedback: None, browser: None, browser_error: None, browser_loading, extension_snapshot: String::new(), display_timeline: None, _resize: resize }
    }
    fn sync_browser(&mut self, window: &Window) {
        if let Some(browser) = self.browser.as_mut() {
            if let Err(e) = browser.sync(window, self.page == SPOTIFY_PAGE) {
                self.browser_error = Some(format!("WebView layout failed: {e}"));
                // Drop an unusable child rather than leave it covering native controls.
                self.browser = None;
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
            .child(div().text_sm().text_color(rgb(MUTED)).mb_4().child("NATIVE / PHASE 3B"));
        for (i, label) in TABS.iter().enumerate() {
            sidebar = sidebar.child(div().id(("nav", i)).p_3().rounded_md().cursor_pointer()
                .bg(rgb(if i == self.page { CARD } else { PANEL }))
                .text_color(rgb(if i == self.page { accent } else { MUTED }))
                .hover(|s| s.bg(rgb(CARD))).child(*label)
                .on_click(cx.listener(move |this, _, window, cx| { this.page = i; this.sync_browser(window); cx.notify(); })));
        }
        sidebar = sidebar.child(div().mt_4().text_sm().text_color(rgb(MUTED)).child(if self.state.attached.is_some() { "Media session connected" } else { "No media session attached" }));
        let mut content = div().flex_1().min_w_0().flex().flex_col().gap_4().p_6()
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
            1 => { content = content.child(div().text_color(rgb(MUTED)).child("Your real library and search are available in the Spotify tab. Native library synchronization is not implemented yet.")); }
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
                        .on_click(cx.listener(|this, _, _, cx| { if !this.browser_loading.get() { this.browser = None; this.browser_error = None; this.command(Command::Detach, cx); cx.notify(); } })));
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
            titlebar: Some(gpui::TitlebarOptions { title: Some(SharedString::from("Rustify Native — GPUI Timeline")), ..Default::default() }),
            ..Default::default()
        }, |window, cx| cx.new(|cx| Preview::new(window, cx))).expect("Could not open the GPUI preview window");
        cx.activate(true);
    });
}
