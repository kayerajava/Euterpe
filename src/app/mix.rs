//! The mixer. A strip shows only what is always needed, the rest is in the panel below.

use super::*;

const WIDE: f32 = 92.;

/// The place on a fader or a meter for a loudness.
fn high(level: f32) -> f32 {
    level.max(0.).sqrt().min(1.)
}

impl Euterpe {
    pub(super) fn mix(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let strips: Vec<AnyElement> = self
            .project
            .channels
            .iter()
            .enumerate()
            .map(|(at, c)| {
                let level = self.levels.get(at).copied().unwrap_or(0.);
                self.strip(Owner::Strip(c.id), &c.name, themes::dye(c.color), &c.strip, [level; 2], Some((c.id, c.strip.mute, c.strip.solo)), cx).into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(14.))
            .pb(px(12.))
            .gap(px(12.))
            .child(div().id("strips").flex().flex_1().min_w_0().gap(px(4.)).overflow_x_scroll().children(strips))
            .child(div().w(px(1.)).h_full().bg(rgb(ui().field)))
            .child(self.strip(Owner::Master, "Master", ui().accent, &self.project.master, self.master, None, cx))
    }

    #[allow(clippy::too_many_arguments)]
    fn strip(&self, owner: Owner, name: &str, color: u32, all: &dyn Knobs, level: Frame, side: Option<(u32, bool, bool)>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let picked = match owner {
            Owner::Strip(id) => id == self.channel && !self.on_master,
            _ => self.on_master,
        };
        let place = all.knobs()[0].place(all.get(0));
        let area = Place::default();
        let (seen, drag) = (area.clone(), area);
        let quiet = side.is_some_and(|s| s.1);
        let select = move |this: &mut Self, cx: &mut Context<Self>| match owner {
            Owner::Strip(id) => this.pick_channel(id, cx),
            _ => {
                this.on_master = true;
                cx.notify();
            }
        };
        let flag = |id: &'static str, words: &'static str, on: bool, of: u32, hint: &'static str| {
            div().id((id, of as usize)).flex().flex_1().items_center().justify_center().h(px(26.)).rounded(px(7.)).cursor_pointer().text_size(px(12.)).tooltip(tip(hint))
                .map(|d| if on { d.bg(rgb(ui().accent)).text_color(rgb(ui().paper)).font_weight(FontWeight::SEMIBOLD) } else { d.bg(rgb(ui().slot)).text_color(rgb(ui().muted)).hover(|s| s.bg(rgb(ui().field))) })
                .child(words)
        };
        let faders = canvas(
            move |bounds, _, _| seen.set(bounds),
            move |bounds, (), window, _| {
                let (x, y, w, h): (f32, f32, f32, f32) = (bounds.left().into(), bounds.top().into(), bounds.size.width.into(), bounds.size.height.into());
                let c = ui();
                let middle = x + w / 2.;
                for (i, level) in level.iter().enumerate() {
                    let left = middle + 9. + i as f32 * 7.;
                    window.paint_quad(block(left, y, 5., h, rgb(c.field), 2.5));
                    let tall = high(*level) * h;
                    let face = if *level > 0.96 { c.red } else { color };
                    window.paint_quad(block(left, y + h - tall, 5., tall, rgb(face), 2.5));
                }
                let rail = middle - 11.;
                window.paint_quad(block(rail - 2., y, 4., h, rgb(c.field), 2.));
                let at = y + h - place * h;
                window.paint_quad(block(rail - 2., at, 4., y + h - at, dim(color, 0.7), 2.));
                // Where nothing is made louder or softer.
                let usual = y + h * (1. - 0.8 / 1.5);
                window.paint_quad(block(rail - 15., usual - 0.5, 8., 1., rgb(c.faint), 0.));
                let top = at.clamp(y + 8., y + h - 8.);
                window.paint_quad(block(rail - 13., top - 8., 26., 16., rgb(c.ink), 5.));
                window.paint_quad(block(rail - 8., top - 1., 16., 2., rgb(c.paper), 1.));
            },
        )
        .size_full();
        div()
            .id(SharedString::from(format!("strip-{owner:?}")))
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .w(px(WIDE))
            .h_full()
            .p(px(8.))
            .rounded(px(12.))
            .cursor_pointer()
            .map(|d| if picked { d.bg(rgb(ui().tint)) } else { d.hover(|s| s.bg(rgb(ui().slot))) })
            .child(div().flex_none().w_full().truncate().text_center().text_size(px(12.5)).font_weight(if picked { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }).when(quiet, |d| d.opacity(0.5)).child(name.to_string()))
            .children(side.map(|_| self.knob(owner, all, 1, color, 0., cx)))
            .child(
                div()
                    .id(SharedString::from(format!("fader-{owner:?}")))
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .cursor(CursorStyle::ResizeUpDown)
                    .when(quiet, |d| d.opacity(0.5))
                    .child(faders)
                    .tooltip(tip(all.knobs()[0].text(all.get(0))))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.focus.focus(window, cx);
                        select(this, cx);
                        this.remember();
                        if event.click_count == 2 {
                            let usual = if owner == Owner::Master { Master::default().volume } else { 0.8 };
                            this.knobs(owner).into_iter().for_each(|k| k.set(0, usual));
                            return this.changed(cx);
                        }
                        // It jumps to the mouse only when the handle is somewhere else.
                        let bounds = drag.get();
                        let to = 1. - (event.position.y - bounds.top()) / bounds.size.height;
                        if (to - place).abs() * f32::from(bounds.size.height) > 9. {
                            this.turn(owner, 0, to, cx);
                        }
                        this.drag = Some(Drag::Fader { owner, area: drag.clone() });
                    })),
            )
            .children(side.map(|(id, mute, solo)| {
                div().flex().flex_none().gap(px(4.)).w_full()
                    .child(flag("m", "M", mute, id, "Mute").on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.edit(cx, |p| p.channel_mut(id).into_iter().for_each(|c| c.strip.mute = !mute));
                    })))
                    .child(flag("s", "S", solo, id, "Hear only this").on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.edit(cx, |p| p.channel_mut(id).into_iter().for_each(|c| c.strip.solo = !solo));
                    })))
            }))
            .on_click(cx.listener(move |this, _, _, cx| select(this, cx)))
            .when_some(side, |d, (id, ..)| d.on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| this.channel_menu(id, event.position, cx))))
    }
}
