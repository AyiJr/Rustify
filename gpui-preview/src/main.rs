use gpui::{div, prelude::*, px, rgb, size, App, Application, Bounds, Context, SharedString, Window, WindowBounds, WindowOptions};

const BG: u32 = 0x101113;
const PANEL: u32 = 0x181b1e;
const CARD: u32 = 0x22262b;
const TEXT: u32 = 0xf2f4f5;
const MUTED: u32 = 0xa3aab2;
const ACCENTS: [u32; 3] = [0x45dc99, 0xa99cf9, 0x75baff];
const TABS: [&str; 4] = ["Home", "Library", "Now playing", "Settings"];
const TRACKS: [(&str, &str, u32); 4] = [
    ("Midnight Radio", "Demo artist", 0x364d65),
    ("After Hours", "Demo artist", 0x63435b),
    ("Soft Focus", "Demo artist", 0x37554b),
    ("Daybreak", "Demo artist", 0x63543c),
];

#[derive(Default)]
struct Preview { page: usize, selected: usize, playing: bool, accent: usize }

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = ACCENTS[self.accent];
        let (track, artist, cover) = TRACKS[self.selected];
        let mut sidebar = div().w(px(210.)).flex_none().flex().flex_col().gap_2().p_4().bg(rgb(PANEL))
            .child(div().text_xl().text_color(rgb(accent)).child("Rustify"))
            .child(div().text_sm().text_color(rgb(MUTED)).mb_4().child("NATIVE / PHASE 2A"));
        for (i, label) in TABS.iter().enumerate() {
            sidebar = sidebar.child(div().id(("nav", i)).p_3().rounded_md().cursor_pointer()
                .bg(rgb(if i == self.page { CARD } else { PANEL }))
                .text_color(rgb(if i == self.page { accent } else { MUTED }))
                .hover(|s| s.bg(rgb(CARD))).child(*label)
                .on_click(cx.listener(move |this, _, _, cx| { this.page = i; cx.notify(); })));
        }
        sidebar = sidebar.child(div().mt_4().text_sm().text_color(rgb(MUTED)).child("Local UI prototype\nNo Spotify session attached"));

        let mut content = div().flex_1().min_w_0().flex().flex_col().gap_4().p_6()
            .child(div().text_sm().text_color(rgb(accent)).child("NATIVE WORKSPACE  /  DEMO DATA"))
            .child(div().text_2xl().child(TABS[self.page]));
        match self.page {
            0 | 1 => {
                content = content.child(div().text_color(rgb(MUTED)).child(if self.page == 0 {
                    "A quieter space for your music. Select a sample to preview the player."
                } else { "Sample library. Your real Spotify playlists are not connected yet." }));
                let mut row = div().flex().flex_wrap().gap_3();
                for (i, (name, artist, color)) in TRACKS.iter().copied().enumerate() {
                    row = row.child(div().id(("track", i)).w(px(145.)).flex().flex_col().gap_2().p_3()
                        .bg(rgb(CARD)).rounded_lg().cursor_pointer().hover(|s| s.opacity(0.8))
                        .child(div().h(px(92.)).rounded_md().bg(rgb(color)).flex().items_center().justify_center()
                            .text_2xl().child("♫"))
                        .child(name).child(div().text_sm().text_color(rgb(MUTED)).child(artist))
                        .on_click(cx.listener(move |this, _, _, cx| { this.selected = i; this.playing = true; cx.notify(); })));
                }
                content = content.child(row);
            }
            2 => {
                content = content.child(div().size(px(170.)).rounded_lg().bg(rgb(cover)).flex().items_center().justify_center().text_2xl().child("♫"))
                    .child(div().text_xl().child(track)).child(div().text_color(rgb(MUTED)).child(artist))
                    .child(div().text_sm().text_color(rgb(MUTED)).child("Preview state only — audio is not playing."));
            }
            _ => {
                content = content.child(div().text_color(rgb(MUTED)).child("Appearance / Accent color"))
                    .child(div().id("accent").w(px(220.)).p_3().rounded_md().bg(rgb(accent)).text_color(rgb(BG)).cursor_pointer()
                        .child("Cycle accent color").on_click(cx.listener(|this, _, _, cx| { this.accent = (this.accent + 1) % ACCENTS.len(); cx.notify(); })))
                    .child(div().text_sm().text_color(rgb(MUTED)).child("Spotify login, playback and filtering remain in the separate Phase 1 application."));
            }
        }
        let player = div().h(px(88.)).flex_none().bg(rgb(PANEL)).flex().items_center().gap_4().px_4()
            .child(div().size(px(48.)).rounded_md().bg(rgb(cover)))
            .child(div().w(px(175.)).flex().flex_col().child(track).child(div().text_sm().text_color(rgb(MUTED)).child(artist)))
            .child(div().flex_1().flex().items_center().justify_center().gap_3()
                .child(div().id("previous").p_3().rounded_md().bg(rgb(CARD)).cursor_pointer().child("Prev")
                    .on_click(cx.listener(|this, _, _, cx| { this.selected = (this.selected + TRACKS.len() - 1) % TRACKS.len(); cx.notify(); })))
                .child(div().id("play").p_3().rounded_lg().bg(rgb(accent)).text_color(rgb(BG)).cursor_pointer()
                    .child(if self.playing { "Pause" } else { "Play" })
                    .on_click(cx.listener(|this, _, _, cx| { this.playing = !this.playing; cx.notify(); })))
                .child(div().id("next").p_3().rounded_md().bg(rgb(CARD)).cursor_pointer().child("Next")
                    .on_click(cx.listener(|this, _, _, cx| { this.selected = (this.selected + 1) % TRACKS.len(); cx.notify(); }))))
            .child(div().text_sm().text_color(rgb(MUTED)).child(if self.playing { "DEMO / Playing" } else { "DEMO / Paused" }));
        div().size_full().flex().flex_col().bg(rgb(BG)).text_color(rgb(TEXT))
            .child(div().flex_1().min_h_0().flex().child(sidebar).child(content)).child(player)
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1040.), px(680.)), cx);
        cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions { title: Some(SharedString::from("Rustify Native — GPUI Preview")), ..Default::default() }),
            ..Default::default()
        }, |_, cx| cx.new(|_| Preview::default())).expect("Could not open the GPUI preview window");
        cx.activate(true);
    });
}
