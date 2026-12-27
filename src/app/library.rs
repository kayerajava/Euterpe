//! All sounds to choose from. A click lets one be heard.

use super::*;

pub struct Library {
    pub open: bool,
    /// The channel that gets another sound, or nothing to add a new one.
    pub target: Option<u32>,
    group: Option<&'static str>,
    picked: Option<&'static str>,
    search: Entity<InputState>,
    _watch: Subscription,
}

impl Library {
    pub fn new(window: &mut Window, cx: &mut Context<Euterpe>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search sounds"));
        let watch = cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => {
                if let Some(preset) = this.found(cx).first().copied() {
                    this.take(preset, window, cx);
                }
            }
            _ => {}
        });
        Self { open: false, target: None, group: Some(GROUPS[0]), picked: None, search, _watch: watch }
    }
}

impl Euterpe {
    pub(super) fn open_library(&mut self, target: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        self.library.open = true;
        self.library.target = target;
        let name = target.and_then(|id| self.project.channel(id)).map(|c| c.name.clone());
        self.library.picked = presets().iter().find(|p| Some(p.name) == name.as_deref()).map(|p| p.name);
        if let Some(preset) = self.library.picked.map(preset) {
            self.library.group = Some(preset.group);
        }
        self.library.search.clone().update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    pub(super) fn close_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.library.open = false;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn found(&self, cx: &App) -> Vec<&'static Preset> {
        let words = self.library.search.read(cx).value().trim().to_lowercase();
        // A search looks everywhere.
        let fits = |p: &&Preset| if words.is_empty() { self.library.group.is_none_or(|g| g == p.group) } else { p.name.to_lowercase().contains(&words) || p.group.to_lowercase().contains(&words) };
        presets().iter().filter(fits).collect()
    }

    /// Adds the sound, or gives it to the channel that asked for one.
    fn take(&mut self, preset: &'static Preset, window: &mut Window, cx: &mut Context<Self>) {
        match self.library.target {
            Some(id) => self.swap(id, preset, cx),
            None => {
                let id = self.project.fresh_id();
                self.edit(cx, |p| p.channels.push(preset.channel(id)));
                self.pick_channel(id, cx);
            }
        }
        self.close_library(window, cx);
    }

    fn swap(&mut self, id: u32, preset: &'static Preset, cx: &mut Context<Self>) {
        if self.project.channel(id).is_none_or(|c| c.sound == preset.sound) {
            return;
        }
        self.edit(cx, |p| {
            if let Some(c) = p.channel_mut(id) {
                (c.name, c.color, c.sound, c.pumps) = (preset.name.into(), preset.color, preset.sound.clone(), preset.pumps);
            }
        });
    }

    fn pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            this.update_in(cx, |this, window, cx| {
                for path in &paths {
                    let end = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    this.add_file(path, &end, cx);
                }
                this.close_library(window, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn library_layer(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.library.open {
            return None;
        }
        let searching = !self.library.search.read(cx).value().trim().is_empty();
        let groups: Vec<AnyElement> = GROUPS.iter().enumerate().map(|(i, name)| {
            let on = !searching && self.library.group == Some(name);
            div().id(("group", i)).flex().flex_none().items_center().h(px(34.)).px(px(12.)).rounded(px(8.)).cursor_pointer()
                .map(|d| if on { d.bg(rgb(ui().tint)).font_weight(FontWeight::SEMIBOLD) } else { d.text_color(rgb(ui().muted)).hover(|s| s.bg(rgb(ui().slot))) })
                .child(*name)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.library.group = Some(name);
                    this.library.search.clone().update(cx, |input, cx| input.set_value("", window, cx));
                    cx.notify();
                }))
                .into_any_element()
        }).collect();
        let replaces = self.library.target.is_some();
        let sounds: Vec<AnyElement> = self.found(cx).into_iter().enumerate().map(|(i, preset)| {
            let on = self.library.picked == Some(preset.name);
            div().id(("sound", i)).group("sound").flex().flex_none().items_center().gap(px(10.)).h(px(38.)).pl(px(12.)).pr(px(5.)).rounded(px(8.)).cursor_pointer()
                .map(|d| if on { d.bg(rgb(ui().tint)) } else { d.hover(|s| s.bg(rgb(ui().slot))) })
                .child(div().flex_none().w(px(5.)).h(px(18.)).rounded_full().bg(rgb(themes::dye(preset.color))))
                .child(div().flex_1().min_w_0().truncate().child(preset.name))
                .when(searching, |d| d.child(div().text_size(px(12.)).text_color(rgb(ui().muted)).child(preset.group)))
                .child(
                    div().id(("take", i)).flex().flex_none().items_center().h(px(28.)).px(px(12.)).rounded(px(8.)).cursor_pointer().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD)
                        .bg(rgb(ui().accent)).text_color(rgb(ui().paper)).hover(|s| s.opacity(0.88)).child(if replaces { "Use" } else { "Add" })
                        .when(!on, |d| d.invisible().group_hover("sound", |s| s.visible()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.take(preset, window, cx);
                        })),
                )
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    if event.click_count() == 2 {
                        return this.take(preset, window, cx);
                    }
                    this.library.picked = Some(preset.name);
                    this.studio.try_out(preset.channel(u32::MAX), preset.key);
                    this.wake(cx);
                }))
                .into_any_element()
        }).collect();
        let empty = sounds.is_empty();
        let high = (f32::from(window.viewport_size().height) - TOP - 40.).min(560.);
        Some(
            div().id("library-back").absolute().inset_0().occlude().on_any_mouse_down(cx.listener(|this, _, window, cx| this.close_library(window, cx))).child(
                div()
                    .id("library")
                    .absolute()
                    .left(px(24.))
                    .top(px(TOP + 14.))
                    .w(px(580.))
                    .h(px(high))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(12.))
                    .rounded(px(16.))
                    .bg(rgb(ui().paper))
                    .border_1()
                    .border_color(rgb(ui().field))
                    .shadow_xl()
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .child(
                        div().flex().flex_none().items_center().gap(px(8.)).child(div().flex_1().child(Input::new(&self.library.search).prefix(icon("search", 16., ui().muted)).h(px(38.))))
                            .child(word("from-file", "").h(px(38.)).bg(rgb(ui().slot)).child(icon("folder", 16., ui().muted)).child("From a file").tooltip(tip("WAV, MP3, FLAC, OGG or SF2")).on_click(cx.listener(|this, _, window, cx| this.pick_file(window, cx)))),
                    )
                    .child(
                        div().flex().flex_1().min_h_0().gap(px(12.))
                            .child(div().id("groups").flex().flex_col().flex_none().gap(px(2.)).w(px(168.)).overflow_y_scroll().children(groups))
                            .child(div().id("sounds").flex().flex_col().flex_1().min_w_0().gap(px(2.)).overflow_y_scroll().children(sounds)
                                .when(empty, |d| d.child(div().p(px(12.)).text_color(rgb(ui().muted)).child("No sound has that name.")))),
                    ),
            ),
        )
    }
}
