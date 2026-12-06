mod media;
use gpui::{div, prelude::*, px, rgb, size, App, Application, Bounds, Context, SharedString, Window, WindowBounds, WindowOptions};
use media::{Command, State};
use std::{sync::mpsc::SyncSender, time::Duration};

const BG: u32 = 0x101113;
const PANEL: u32 = 0x181b1e;
const CARD: u32 = 0x22262b;
const TEXT: u32 = 0xf2f4f5;
const MUTED: u32 = 0xa3aab2;
const ACCENTS: [u32; 3] = [0x45dc99, 0xa99cf9, 0x75baff];
const TABS: [&str; 4] = ["Home", "Library", "Now playing", "Settings"];

struct Preview { page: usize, accent: usize, state: State, tx: SyncSender<Command>, feedback: Option<String> }
impl Preview {
    fn new(cx: &mut Context<Self>) -> Self {
        let (tx, shared) = media::start();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |weak, cx| {
            loop {
                executor.timer(Duration::from_millis(500)).await;
                let Ok(state) = shared.lock().map(|s| s.clone()) else { break };
                if weak.update(cx, |this, cx| {
                    if this.state != state { this.state = state; this.feedback = None; cx.notify(); }
                }).is_err() { break; }
            }
        }).detach();
        Self { page: 0, accent: 0, state: State::default(), tx, feedback: None }
    }
    fn command(&mut self, command: Command, cx: &mut Context<Self>) {
        self.feedback = Some(match self.tx.try_send(command) { Ok(()) => "Request sent to media bridge…".into(), Err(e) => format!("Media bridge unavailable: {e}") });
        cx.notify();
    }
}
impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = ACCENTS[self.accent];
        let mut sidebar = div().w(px(210.)).flex_none().flex().flex_col().gap_2().p_4().bg(rgb(PANEL))
            .child(div().text_xl().text_color(rgb(accent)).child("Rustify"))
            .child(div().text_sm().text_color(rgb(MUTED)).mb_4().child("NATIVE / PHASE 2B"));
        for (i, label) in TABS.iter().enumerate() {
            sidebar = sidebar.child(div().id(("nav", i)).p_3().rounded_md().cursor_pointer()
                .bg(rgb(if i == self.page { CARD } else { PANEL }))
                .text_color(rgb(if i == self.page { accent } else { MUTED }))
                .hover(|s| s.bg(rgb(CARD))).child(*label)
                .on_click(cx.listener(move |this, _, _, cx| { this.page = i; cx.notify(); })));
        }
        sidebar = sidebar.child(div().mt_4().text_sm().text_color(rgb(MUTED)).child(if self.state.attached.is_some() { "Media session connected" } else { "No media session attached" }));
        let mut content = div().flex_1().min_w_0().flex().flex_col().gap_4().p_6()
            .child(div().text_sm().text_color(rgb(accent)).child("NATIVE WORKSPACE / WINDOWS MEDIA BRIDGE"))
            .child(div().text_2xl().child(TABS[self.page]));
        match self.page {
            0 => {
                content = content.child(div().text_color(rgb(MUTED)).child("Play music in Rustify Phase 1, verify the active media source below, then attach it."));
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
            1 => { content = content.child(div().text_color(rgb(MUTED)).child("Playlist and library access remain in Phase 1. Windows media controls do not provide Spotify library data.")); }
            2 => {
                if let Some(track) = &self.state.attached {
                    content = content.child(div().size(px(170.)).rounded_lg().bg(rgb(CARD)).flex().items_center().justify_center().text_2xl().child("♫"))
                        .child(div().text_xl().child(track.title.clone())).child(track.artist.clone())
                        .child(div().text_color(rgb(MUTED)).child(track.album.clone()))
                        .child(div().text_sm().text_color(rgb(MUTED)).child(track.source.clone()));
                } else { content = content.child(div().text_color(rgb(MUTED)).child("Attach a media session from Home first.")); }
            }
            _ => {
                content = content.child(div().text_color(rgb(MUTED)).child("Appearance / Accent color"))
                    .child(div().id("accent").w(px(220.)).p_3().rounded_md().bg(rgb(accent)).text_color(rgb(BG)).cursor_pointer()
                        .child("Cycle accent color").on_click(cx.listener(|this, _, _, cx| { this.accent = (this.accent + 1) % ACCENTS.len(); cx.notify(); })))
                    .child(div().text_sm().text_color(rgb(MUTED)).child("Phase 1 remains unchanged. This companion uses Windows media controls only; no Spotify credentials or browser profile access."));
            }
        }
        content = content.child(div().text_sm().text_color(rgb(MUTED)).child(self.feedback.clone().unwrap_or_else(|| self.state.message.clone())));
        let t = self.state.attached.as_ref();
        let playing = t.is_some_and(|t| t.playing);
        let toggle = t.is_some_and(|t| t.can_toggle);
        let prev = t.is_some_and(|t| t.can_prev);
        let next = t.is_some_and(|t| t.can_next);
        let mut controls = div().flex_1().flex().items_center().justify_center().gap_3();
        for (id, label, enabled, command, primary) in [("prev", "Prev", prev, Command::Previous, false), ("play", if playing { "Pause" } else { "Play" }, toggle, Command::Toggle, true), ("next", "Next", next, Command::Next, false)] {
            let mut btn = div().id(id).p_3().rounded_md().bg(rgb(if primary && enabled { accent } else { CARD }))
                .text_color(rgb(if primary && enabled { BG } else if enabled { TEXT } else { MUTED })).child(label);
            if enabled { btn = btn.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| { this.command(command.clone(), cx); })); }
            controls = controls.child(btn);
        }
        let player = div().h(px(88.)).flex_none().bg(rgb(PANEL)).flex().items_center().gap_4().px_4()
            .child(div().size(px(48.)).rounded_md().bg(rgb(CARD)).flex().items_center().justify_center().child("♫"))
            .child(div().w(px(190.)).min_w_0().flex().flex_col()
                .child(t.map(|x| x.title.clone()).unwrap_or_else(|| "Not connected".into()))
                .child(div().text_sm().text_color(rgb(MUTED)).child(t.map(|x| x.artist.clone()).unwrap_or_default())))
            .child(controls).child(div().text_sm().text_color(rgb(MUTED)).child(if t.is_none() { "OFFLINE" } else if playing { "LIVE / Playing" } else { "LIVE / Not playing" }));
        div().size_full().flex().flex_col().bg(rgb(BG)).text_color(rgb(TEXT))
            .child(div().flex_1().min_h_0().flex().child(sidebar).child(content)).child(player)
    }
}
fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1040.), px(680.)), cx);
        cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions { title: Some(SharedString::from("Rustify Native — GPUI Media Bridge")), ..Default::default() }),
            ..Default::default()
        }, |_, cx| cx.new(Preview::new)).expect("Could not open the GPUI preview window");
        cx.activate(true);
    });
}
