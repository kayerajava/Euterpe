//! The step sequencer: one row for each sound, sixteen steps for each bar.

use super::*;

const STEPS: u32 = 16;
const SWINGS: [(&str, f32); 4] = [("No swing", 0.), ("Light swing", 0.18), ("Swing", 0.35), ("Heavy swing", 0.6)];

impl Euterpe {
    pub(super) fn beat_tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bars = self.pattern().bars;
        let swing = SWINGS.iter().min_by(|a, b| (a.1 - self.project.swing).abs().total_cmp(&(b.1 - self.project.swing).abs())).map_or("", |s| s.0);
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .child(self.pattern_picker(cx))
            // Which bar the steps belong to.
            .when(bars > 1, |d| {
                d.child(div().flex().gap(px(4.)).children((0..bars.min(16)).map(|i| {
                    let on = i == self.page;
                    div().id(("page", i as usize)).flex().items_center().justify_center().size(px(26.)).rounded(px(7.)).cursor_pointer().text_size(px(12.5))
                        .map(|d| if on { d.bg(rgb(ui().tint)).font_weight(FontWeight::SEMIBOLD) } else { d.text_color(rgb(ui().muted)).hover(|s| s.bg(rgb(ui().slot))) })
                        .child(format!("{}", i + 1))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.page = i;
                            cx.notify();
                        }))
                })))
            })
            .child(word("swing", swing).text_color(rgb(ui().muted)).child(icon("chevron-down", 13., ui().muted)).on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                let now = this.project.swing;
                let all = SWINGS.iter().map(|(name, swing)| Entry::Do((*name).into(), "", (swing - now).abs() < 0.05, Act::Swing(*swing))).collect();
                this.open_menu(event.position() + point(px(-20.), px(18.)), all, cx);
            })))
    }

    pub(super) fn beat(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let here = (self.studio.meters.playing() && !self.whole_song).then(|| self.studio.meters.place() as u32);
        let step = here.filter(|t| t / BAR == self.page).map(|t| t % BAR / STEP);
        let rows: Vec<AnyElement> = self
            .project
            .channels
            .iter()
            .enumerate()
            .map(|(at, c)| {
                let line = if c.sound.is_drum() { self.steps(c, step, cx).into_any_element() } else { self.preview(c, here, cx).into_any_element() };
                div().flex().items_center().gap(px(12.)).child(self.head(at, c, cx)).child(line).into_any_element()
            })
            .collect();
        let area = self.steps_area.clone();
        div()
            .id("beat")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(14.))
            .pb(px(12.))
            .gap(px(4.))
            // The numbers of the beats, and the place that the mouse is measured against.
            .child(
                div().flex().flex_none().gap(px(12.)).h(px(18.)).child(div().w(px(HEADS)).flex_none()).child(
                    div().relative().flex().flex_1().child(canvas(move |bounds, _, _| area.set(bounds), |_, _, _, _| ()).absolute().size_full()).children((0..4).map(|i| {
                        div().flex_1().pl(px(4.)).text_size(px(11.5)).text_color(rgb(if step.is_some_and(|s| s / 4 == i) { ui().accent } else { ui().muted })).child(format!("{}", i + 1))
                    })),
                ),
            )
            .children(rows)
            .child(self.add_button(cx))
    }

    /// The steps of a drum.
    fn steps(&self, channel: &Channel, now: Option<u32>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = channel.id;
        let color = themes::dye(channel.color);
        let from = self.page * BAR;
        let mut loud = [0f32; STEPS as usize];
        for note in self.pattern().of(id).iter().filter(|n| n.at >= from && n.at < from + BAR) {
            let step = &mut loud[((note.at - from) / STEP) as usize];
            *step = step.max(note.vel.max(0.05));
        }
        div().flex().flex_1().h(px(44.)).when(channel.strip.mute, |d| d.opacity(0.45)).children((0..STEPS).map(|i| {
            let vel = loud[i as usize];
            let plain = if i / 4 % 2 == 0 { ui().field } else { ui().slot };
            let lit = now == Some(i);
            let face = match (vel > 0., lit) {
                (true, true) => between(color, if ui().dark { 0xFFFFFF } else { 0 }, 0.25),
                (true, false) => between(plain, color, 0.3 + vel * 0.7),
                (false, true) => between(plain, ui().ink, 0.16),
                (false, false) => plain,
            };
            div()
                .id(SharedString::from(format!("step-{id}-{i}")))
                .group("step")
                .flex_1()
                .h_full()
                .p(px(2.5))
                .cursor_pointer()
                .child(div().size_full().rounded(px(8.)).bg(rgb(face)).when(vel == 0., |d| d.group_hover("step", |s| s.bg(rgb(between(plain, color, 0.3))))))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    this.pick_channel(id, cx);
                    this.remember();
                    let on = vel == 0.;
                    let step = this.step_at(event.position);
                    this.paint_steps(id, on, step, step, cx);
                    this.drag = Some(Drag::Steps { channel: id, on, last: step });
                    if on && !this.studio.meters.playing() {
                        this.press(id, ROOT, 0.8, cx);
                    }
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.remember();
                    let step = this.step_at(event.position);
                    this.paint_steps(id, false, step, step, cx);
                }))
                // The wheel makes a step louder or softer.
                .when(vel > 0., |d| d.tooltip(tip(format!("{:.0}%. Ctrl and scroll to change.", vel * 100.))))
                .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                    let up: f32 = event.delta.pixel_delta(px(20.)).y.into();
                    if vel == 0. || up == 0. || !event.modifiers.control {
                        return;
                    }
                    cx.stop_propagation();
                    let (pattern, at) = (this.pattern, this.page * BAR + i * STEP);
                    this.edit(cx, |p| {
                        let notes = p.pattern_mut(pattern).and_then(|p| p.notes.get_mut(&id));
                        for note in notes.into_iter().flatten().filter(|n| n.at / STEP == at / STEP) {
                            note.vel = (note.vel + up.signum() * 0.1).clamp(0.1, 1.);
                        }
                    });
                }))
        }))
    }

    /// The step under the mouse, counted from the start of the pattern.
    pub(super) fn step_at(&self, mouse: Point<Pixels>) -> u32 {
        let area = self.steps_area.get();
        let place = (mouse.x - area.left()) / area.size.width.max(px(1.));
        self.page * BAR / STEP + (place * STEPS as f32).clamp(0., STEPS as f32 - 1.) as u32
    }

    /// Paints all steps from one to another, since a fast mouse jumps over some.
    pub(super) fn paint_steps(&mut self, channel: u32, on: bool, from: u32, to: u32, cx: &mut Context<Self>) {
        let pattern = self.pattern;
        let Some(pattern) = self.project.pattern_mut(pattern) else { return };
        let notes = pattern.notes.entry(channel).or_default();
        let mut new = false;
        for step in from.min(to)..=from.max(to) {
            if notes.iter().any(|n| n.at / STEP == step) == on {
                continue;
            }
            new = true;
            if on {
                notes.push(Note { at: step * STEP, len: STEP, key: ROOT, vel: 0.8 });
            } else {
                notes.retain(|n| n.at / STEP != step);
            }
        }
        if new {
            self.changed(cx);
        }
    }

    /// The notes of an instrument, small. A click opens them.
    fn preview(&self, channel: &Channel, here: Option<u32>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, color, len) = (channel.id, themes::dye(channel.color), self.pattern().len());
        let notes = self.pattern().of(id).to_vec();
        let empty = notes.is_empty();
        div()
            .id(("preview", id as usize))
            .relative()
            .flex()
            .flex_1()
            .h(px(44.))
            .px(px(2.5))
            .py(px(2.5))
            .cursor_pointer()
            .when(channel.strip.mute, |d| d.opacity(0.45))
            .child(
                div().relative().flex().size_full().items_center().rounded(px(8.)).overflow_hidden().bg(rgb(ui().slot)).hover(|s| s.bg(rgb(ui().field)))
                    .when(empty, |d| d.pl(px(14.)).text_size(px(12.5)).text_color(rgb(ui().muted)).child("Write notes"))
                    .child(canvas(|_, _, _| (), move |bounds, (), window, _| {
                        let area = Bounds::new(bounds.origin + point(px(4.), px(6.)), bounds.size - size(px(8.), px(12.)));
                        small_notes(&notes, len, area, rgb(color), window);
                        if let Some(t) = here {
                            let x: f32 = (area.left() + area.size.width * (t as f32 / len as f32)).into();
                            window.paint_quad(block(x, bounds.top().into(), 2., bounds.size.height.into(), rgb(ui().accent), 0.));
                        }
                    }).absolute().inset_0().size_full()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.pick_channel(id, cx);
                this.show(View::Notes, cx);
            }))
    }
}
