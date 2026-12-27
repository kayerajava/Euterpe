//! The song: a lane for each pattern, drawn into bars.

use super::*;

const LANE: f32 = 48.;
const RULER: f32 = 28.;

pub struct Lanes {
    area: Place,
    /// The first bar that is seen, and pixels for a bar.
    from: f32,
    wide: f32,
    /// The clips before a drag began.
    before: Vec<Clip>,
}

impl Default for Lanes {
    fn default() -> Self {
        Self { area: Place::default(), from: 0., wide: 46., before: Vec::new() }
    }
}

#[derive(Clone, Copy)]
pub enum Pull {
    Draw { pattern: u32, from: u32 },
    Move { clip: Clip, grab: f32 },
    Size { clip: Clip },
    Erase { pattern: u32 },
    Ruler { from: u32 },
}

impl Euterpe {
    pub(super) fn lane_tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bars = self.project.bars();
        let seconds = bars as f32 * 240. / self.project.bpm;
        let words = if bars == 0 { "Empty".to_string() } else { format!("{bars} bars, {}:{:02}", seconds as u32 / 60, seconds as u32 % 60) };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(word("new-pattern", "").child(icon("plus", 16., ui().accent)).child("New pattern").on_click(cx.listener(|this, _, _, cx| this.new_pattern(cx))))
            .child(div().text_size(px(13.)).text_color(rgb(ui().muted)).child(words))
            .children(self.repeat.map(|(from, to)| {
                word("repeat", format!("Repeats {} to {}", from + 1, to)).bg(rgb(ui().tint)).child(icon("close", 13., ui().muted)).on_click(cx.listener(|this, _, _, cx| this.set_repeat(None, cx)))
            }))
    }

    fn set_repeat(&mut self, bars: Option<(u32, u32)>, cx: &mut Context<Self>) {
        self.repeat = bars;
        self.studio.send(Msg::Loop(bars));
        cx.notify();
    }

    fn lane_head(&self, pattern: &Pattern, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, picked) = (pattern.id, pattern.id == self.pattern);
        div()
            .id(("lane", id as usize))
            .group("lane")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .w(px(HEADS))
            .h(px(LANE - 4.))
            .mb(px(4.))
            .px(px(10.))
            .rounded(px(10.))
            .cursor_pointer()
            .map(|d| if picked { d.bg(rgb(ui().tint)).font_weight(FontWeight::SEMIBOLD) } else { d.hover(|s| s.bg(rgb(ui().slot))) })
            .child(div().flex_none().size(px(10.)).rounded_full().bg(rgb(themes::dye(pattern.color))))
            .child(self.name(Named::Pattern(id), &pattern.name))
            .child(button(("open", id as usize), icon("chevron-right", 15., ui().muted), "Open this pattern").size(px(26.)).invisible().group_hover("lane", |s| s.visible()).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.pick_pattern(id, cx);
                // Straight to the notes, if notes are all that it has.
                let first = this.pattern().notes.iter().find(|n| !n.1.is_empty()).map(|n| *n.0);
                let tuned = first.and_then(|c| this.project.channel(c)).is_some_and(|c| !c.sound.is_drum());
                if let (Some(channel), true) = (first, tuned) {
                    this.pick_channel(channel, cx);
                }
                this.show(if tuned { View::Notes } else { View::Beat }, cx);
            })))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.pick_pattern(id, cx);
                if event.click_count() == 2 {
                    this.rename(Named::Pattern(id), window, cx);
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| this.pattern_menu(id, event.position, cx)))
    }

    pub(super) fn song(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.lanes.from = self.lanes.from.clamp(0., self.project.bars() as f32 + 32.);
        let heads: Vec<AnyElement> = self.project.patterns.iter().map(|p| self.lane_head(p, cx).into_any_element()).collect();
        let high = self.project.patterns.len() as f32 * LANE;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(px(14.))
            .pb(px(12.))
            .child(
                div().flex().flex_none().gap(px(12.)).h(px(RULER)).child(div().flex_none().w(px(HEADS))).child(
                    div().id("ruler").flex_1().min_w_0().overflow_hidden().cursor_pointer().child(self.ruler()).on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        this.focus.focus(window, cx);
                        let bar = this.bar_at(event.position.x);
                        this.play_whole(true, cx);
                        this.seek((bar * BAR as f32) as u32 / PPQ * PPQ, cx);
                        this.drag = Some(Drag::Lanes(Pull::Ruler { from: bar as u32 }));
                    })),
                ),
            )
            .child(
                div().id("song").flex_1().min_h_0().overflow_y_scroll().child(
                    div().flex().gap(px(12.)).child(div().flex().flex_col().flex_none().children(heads)).child(
                        div()
                            .id("lanes")
                            .flex_1()
                            .min_w_0()
                            .h(px(high))
                            .overflow_hidden()
                            .child(self.lanes_sheet())
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::lanes_down))
                            .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                this.focus.focus(window, cx);
                                let Some(pattern) = this.lane_at(event.position.y) else { return };
                                this.remember();
                                let bar = this.bar_at(event.position.x) as u32;
                                this.project.clear(pattern, bar, 1);
                                this.changed(cx);
                                this.drag = Some(Drag::Lanes(Pull::Erase { pattern }));
                            }))
                            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                                let by = event.delta.pixel_delta(px(30.));
                                let (x, y): (f32, f32) = (by.x.into(), by.y.into());
                                if event.modifiers.control {
                                    let bar = this.bar_at(event.position.x);
                                    let wide = (this.lanes.wide * (y / 120.).exp()).clamp(12., 220.);
                                    this.lanes.from = bar - (bar - this.lanes.from) * this.lanes.wide / wide;
                                    this.lanes.wide = wide;
                                } else if event.modifiers.shift || x != 0. {
                                    this.lanes.from -= (x + if event.modifiers.shift { y } else { 0. }) / this.lanes.wide;
                                } else {
                                    return;
                                }
                                cx.stop_propagation();
                                cx.notify();
                            })),
                    ),
                ),
            )
    }

    fn bar_at(&self, x: Pixels) -> f32 {
        (f32::from(x - self.lanes.area.get().left()) / self.lanes.wide + self.lanes.from).max(0.)
    }

    fn lane_at(&self, y: Pixels) -> Option<u32> {
        let lane = f32::from(y - self.lanes.area.get().top()) / LANE;
        self.project.patterns.get(lane.max(0.) as usize).map(|p| p.id)
    }

    fn playhead(&self) -> Option<f32> {
        self.whole_song.then(|| self.studio.meters.place() / BAR as f32)
    }

    fn ruler(&self) -> impl IntoElement + use<> {
        let (from, wide, repeat, here) = (self.lanes.from, self.lanes.wide, self.repeat, self.playhead());
        canvas(|_, _, _| (), move |bounds, (), window, cx| {
            let (left, top, w): (f32, f32, f32) = (bounds.left().into(), bounds.top().into(), bounds.size.width.into());
            let x = |bar: f32| left + (bar - from) * wide;
            window.with_content_mask(Some(clip(bounds)), |window| {
                if let Some((a, b)) = repeat {
                    window.paint_quad(block(x(a as f32), top, (b - a) as f32 * wide, RULER - 6., rgb(ui().tint), 6.));
                }
                let every = [1, 2, 4, 8, 16].into_iter().find(|e| *e as f32 * wide > 30.).unwrap_or(16);
                let mut bar = from as u32 / every * every;
                while x(bar as f32) < left + w {
                    text(window, cx, format!("{}", bar + 1), point(px(x(bar as f32) + 4.), px(top + 4.)), 11., rgb(if bar % 4 == 0 { ui().ink } else { ui().muted }), bar % 4 == 0);
                    bar += every;
                }
                if let Some(bar) = here {
                    window.paint_quad(block(x(bar) - 4., top + RULER - 12., 10., 10., rgb(ui().accent), 5.));
                }
            });
        })
        .size_full()
    }

    fn lanes_sheet(&self) -> impl IntoElement + use<> {
        let (area, from, wide, here) = (self.lanes.area.clone(), self.lanes.from, self.lanes.wide, self.playhead());
        let (project, repeat, playing) = (self.project.clone(), self.repeat, self.studio.meters.playing());
        canvas(move |bounds, _, _| area.set(bounds), move |bounds, (), window, cx| {
            let c = ui();
            let (left, top, w, h): (f32, f32, f32, f32) = (bounds.left().into(), bounds.top().into(), bounds.size.width.into(), bounds.size.height.into());
            let x = |bar: f32| left + (bar - from) * wide;
            window.with_content_mask(Some(clip(bounds)), |window| {
                for i in 0..project.patterns.len() {
                    window.paint_quad(block(left, top + i as f32 * LANE, w, LANE - 4., rgb(c.slot), 8.));
                }
                let mut bar = from as u32;
                while x(bar as f32) < left + w {
                    // Four bars belong together.
                    if bar % 4 == 0 || wide > 26. {
                        window.paint_quad(block(x(bar as f32), top, 1., h, dim(c.faint, if bar % 4 == 0 { 0.7 } else { 0.25 }), 0.));
                    }
                    bar += 1;
                }
                for clip in &project.clips {
                    let Some(lane) = project.patterns.iter().position(|p| p.id == clip.pattern) else { continue };
                    let pattern = &project.patterns[lane];
                    let (l, t, long) = (x(clip.bar as f32), top + lane as f32 * LANE, clip.bars as f32 * wide);
                    if l + long < left || l > left + w {
                        continue;
                    }
                    let color = themes::dye(pattern.color);
                    let on = playing && here.is_some_and(|b| b >= clip.bar as f32 && b < (clip.bar + clip.bars) as f32);
                    let face = between(c.paper, color, if on { 0.5 } else { 0.32 });
                    window.paint_quad(block(l + 1., t, long - 2., LANE - 4., rgb(face), 8.));
                    let clip_area = Bounds::new(point(px(l + 1.), px(t)), size(px(long - 2.), px(LANE - 4.))).intersect(&bounds);
                    window.with_content_mask(Some(look::clip(clip_area)), |window| {
                        let turn = pattern.bars as f32 * wide;
                        for i in 0..clip.bars.div_ceil(pattern.bars) {
                            let start = l + i as f32 * turn;
                            if start + turn < left || start > left + w {
                                continue;
                            }
                            if i > 0 {
                                window.paint_quad(block(start, t + 6., 1., LANE - 16., dim(c.ink, 0.25), 0.));
                            }
                            // Drums have one key, so their rows come from the sounds.
                            let notes: Vec<Note> = pattern.notes.iter().enumerate().flat_map(|(row, (id, notes))| {
                                let drum = project.channel(*id).is_some_and(|c| c.sound.is_drum());
                                notes.iter().map(move |n| Note { key: if drum { 60 - row as u8 * 2 } else { n.key }, ..*n })
                            }).collect();
                            let area = Bounds::new(point(px(start + 4.), px(t + 8.)), size(px(turn - 6.), px(LANE - 20.)));
                            small_notes(&notes, pattern.len(), area, rgb(between(color, c.ink, 0.35)), window);
                        }
                    });
                }
                if let Some((a, b)) = repeat {
                    let (a, b) = (x(a as f32), x(b as f32));
                    window.paint_quad(block(left, top, a - left, h, dim(c.paper, 0.55), 0.));
                    window.paint_quad(block(b.max(left), top, left + w - b.max(left), h, dim(c.paper, 0.55), 0.));
                }
                if let Some(bar) = here {
                    window.paint_quad(block(x(bar), top, 2., h, rgb(c.accent), 0.));
                }
                if project.clips.is_empty() {
                    text(window, cx, "Click a lane to place its pattern. Drag to repeat it.", point(px(left + 16.), px(top + 13.)), 13., rgb(c.muted), false);
                }
            });
        })
        .size_full()
    }

    fn lanes_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let (place, Some(pattern)) = (self.bar_at(event.position.x), self.lane_at(event.position.y)) else { return };
        let bar = place as u32;
        self.remember();
        self.pattern = pattern;
        self.page = 0;
        let there = self.project.clips.iter().find(|c| c.pattern == pattern && bar >= c.bar && bar < c.bar + c.bars).copied();
        let pull = match there {
            Some(clip) if ((clip.bar + clip.bars) as f32 - place) * self.lanes.wide < 9. => Pull::Size { clip },
            Some(clip) => Pull::Move { clip, grab: place - clip.bar as f32 },
            None => Pull::Draw { pattern, from: bar },
        };
        // Clips next to a drag must not be eaten for good while it only passes over them.
        self.lanes.before = self.project.clips.iter().filter(|c| Some(**c) != there).copied().collect();
        if let Pull::Draw { .. } = pull {
            let long = self.pattern().bars;
            // It fills the gap, but does not cover the next clip.
            let free = self.project.clips.iter().filter(|c| c.pattern == pattern && c.bar > bar).map(|c| c.bar - bar).min().unwrap_or(u32::MAX);
            self.project.place(pattern, bar, long.min(free));
            self.changed(cx);
        }
        self.drag = Some(Drag::Lanes(pull));
        cx.notify();
    }

    pub(super) fn pull_lanes(&mut self, pull: Pull, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let place = self.bar_at(event.position.x);
        let bar = place as u32;
        let (pattern, from, bars) = match pull {
            Pull::Ruler { from } => {
                let (a, b) = (from.min(bar), from.max(bar) + 1);
                if b - a > 1 || self.repeat.is_some_and(|r| r.0 == from) {
                    self.set_repeat(Some((a, b)), cx);
                }
                return;
            }
            Pull::Erase { pattern } => {
                self.project.clear(pattern, bar, 1);
                return self.changed(cx);
            }
            Pull::Draw { pattern, from } => {
                let long = self.project.pattern(pattern).map_or(1, |p| p.bars);
                if bar < from + long { (pattern, from, long) } else { (pattern, from, bar + 1 - from) }
            }
            Pull::Size { clip } => (clip.pattern, clip.bar, ((place.round() as u32).max(clip.bar + 1)) - clip.bar),
            Pull::Move { clip, grab } => (clip.pattern, (place - grab).round().max(0.) as u32, clip.bars),
        };
        self.project.clips = self.lanes.before.clone();
        self.project.place(pattern, from, bars);
        self.changed(cx);
    }
}
