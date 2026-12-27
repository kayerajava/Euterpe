//! The panel at the bottom: the knobs of what is picked.

use super::*;

/// The knobs that matter most. The others wait behind a button.
const FIRST: [&str; 9] = ["Voices", "Cutoff", "Resonance", "Sweep", "Attack", "Decay", "Release", "Vibrato", "Wobble"];
/// What of the mixer strip is at hand next to a sound.
const NEAR: [usize; 4] = [0, 5, 9, 10];

fn shape(wave: Wave, on: bool) -> impl IntoElement {
    canvas(|_, _, _| (), move |bounds, (), window, _| {
        let (x, y, w, h): (f32, f32, f32, f32) = (bounds.left().into(), bounds.top().into(), bounds.size.width.into(), bounds.size.height.into());
        let mut path = PathBuilder::stroke(px(1.75));
        for i in 0..=24 {
            let t = i as f32 / 24.;
            let turn = t * std::f32::consts::TAU;
            let v = match wave {
                Wave::Sine => turn.sin(),
                Wave::Triangle => if t < 0.25 { t * 4. } else if t < 0.75 { 2. - t * 4. } else { t * 4. - 4. },
                Wave::Saw => if i == 24 { -1. } else { 1. - t * 4. % 2. },
                Wave::Square => if t < 0.5 { 1. } else { -1. },
                Wave::Organ => (turn.sin() + (2. * turn).sin() * 0.7 + (4. * turn).sin() * 0.4) / 1.7,
            };
            let at = point(px(x + t * w), px(y + h / 2. - v * h / 2.));
            if i == 0 { path.move_to(at) } else { path.line_to(at) }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, rgb(if on { ui().paper } else { ui().muted }));
        }
    })
    .w(px(16.))
    .h(px(10.))
}

impl Euterpe {
    pub(super) fn sound_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let channel = self.project.channel(self.channel).cloned();
        let box_of = || div().flex().flex_none().items_center().gap(px(20.)).h(px(156.)).px(px(16.)).rounded(px(14.)).bg(rgb(ui().paper));
        let title = |name: String, line: String| {
            div().flex().flex_col().flex_none().gap(px(4.)).w(px(HEADS - 40.)).child(div().truncate().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(name)).child(div().text_size(px(12.5)).text_color(rgb(ui().muted)).child(line))
        };
        if self.view == View::Mix && self.on_master {
            let master = &self.project.master;
            return box_of().child(title("Master".into(), "Everything goes through here".into())).children(self.groups(Owner::Master, master, &Master::default(), ui().accent, |_| true, cx)).into_any_element();
        }
        let Some(c) = channel else {
            return box_of().child(title("No sound yet".into(), "Add one to start".into())).into_any_element();
        };
        let (id, color) = (c.id, themes::dye(c.color));
        if self.view == View::Mix {
            return box_of()
                .child(title(c.name.clone(), "Its strip in the mixer".into()))
                .child(div().id("knobs").flex().flex_1().min_w_0().gap(px(22.)).overflow_x_scroll().children(self.groups(Owner::Strip(id), &c.strip, &Strip::default(), color, |_| true, cx)))
                .into_any_element();
        }
        // The value that a double click goes back to comes from the preset.
        let from = euterpe_engine::preset(&c.name).sound.clone();
        let usual = if std::mem::discriminant(&from) == std::mem::discriminant(&c.sound) { from } else { c.sound.clone() };
        let synth = matches!(c.sound, Sound::Synth(_));
        let all = self.all_knobs || !synth;
        let groups = self.groups(Owner::Sound(id), c.sound.inner(), usual.inner(), color, |k| all || FIRST.contains(&k.name), cx);
        let near: Vec<AnyElement> = NEAR.iter().map(|i| self.knob(Owner::Strip(id), &c.strip, *i, color, Strip::default().get(*i), cx)).collect();
        box_of()
            .child(
                title(c.name.clone(), match &c.sound {
                    Sound::Synth(_) => "Synth", Sound::Drum(_) => "Drum", Sound::Pluck(_) => "String", Sound::Struck(_) => "Struck", Sound::Sample(_) => "Sample", Sound::Font(_) => "SoundFont",
                }.into())
                .child(
                    div().flex().gap(px(6.)).mt(px(10.))
                        .child(word("swap", "Change").bg(rgb(ui().slot)).on_click(cx.listener(move |this, _, window, cx| this.open_library(Some(id), window, cx))))
                        .when(synth, |d| d.child(word("all", if self.all_knobs { "Fewer knobs" } else { "All knobs" }).text_color(rgb(ui().muted)).on_click(cx.listener(|this, _, _, cx| {
                            this.all_knobs = !this.all_knobs;
                            cx.notify();
                        })))),
                ),
            )
            .child(
                div().id("knobs").flex().flex_1().min_w_0().items_center().gap(px(22.)).overflow_x_scroll().children(self.special(&c, cx)).children(groups),
            )
            .child(div().flex_none().w(px(1.)).h(px(100.)).bg(rgb(ui().field)))
            .child(self.group("Mix", near))
            .into_any_element()
    }

    fn group(&self, name: &'static str, knobs: Vec<AnyElement>) -> AnyElement {
        div().flex().flex_col().flex_none().gap(px(12.)).child(div().pl(px(8.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(ui().muted)).child(name)).child(div().flex().children(knobs)).into_any_element()
    }

    /// The knobs in their groups, in the order in which they are listed.
    fn groups(&self, owner: Owner, all: &dyn Knobs, usual: &dyn Knobs, color: u32, keep: impl Fn(&Knob) -> bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out: Vec<(&'static str, Vec<AnyElement>)> = Vec::new();
        for (i, knob) in all.knobs().iter().enumerate().filter(|(_, k)| keep(k)) {
            let element = self.knob(owner, all, i, color, usual.get(i), cx);
            match out.last_mut() {
                Some((name, list)) if *name == knob.group => list.push(element),
                _ => out.push((knob.group, vec![element])),
            }
        }
        out.into_iter().map(|(name, list)| self.group(name, list)).collect()
    }

    /// What a sound has besides knobs.
    fn special(&mut self, c: &Channel, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = c.id;
        let choice = |key: String, on: bool| {
            div().id(SharedString::from(key)).flex().items_center().justify_center().h(px(28.)).rounded(px(7.)).cursor_pointer().text_size(px(12.5))
                .map(|d| if on { d.bg(rgb(ui().accent)).text_color(rgb(ui().paper)) } else { d.text_color(rgb(ui().muted)).hover(|s| s.bg(rgb(ui().field))) })
        };
        let set = |change: fn(&mut Sound, usize), i: usize| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| this.edit(cx, |p| p.channel_mut(id).into_iter().for_each(|c| change(&mut c.sound, i))))
        };
        Some(match &c.sound {
            Sound::Synth(s) => {
                let line = |key: &'static str, now: Wave, change: fn(&mut Sound, usize)| {
                    div().flex().p(px(3.)).rounded(px(10.)).bg(rgb(ui().slot)).children(Wave::ALL.iter().enumerate().map(|(i, w)| {
                        choice(format!("{key}-{i}"), *w == now).w(px(34.)).child(shape(*w, *w == now)).tooltip(tip(w.name())).on_click(set(change, i))
                    }).collect::<Vec<_>>())
                };
                let one = line("wave", s.one, |s, i| if let Sound::Synth(s) = s { s.one = Wave::ALL[i] });
                let two = line("wave2", s.two, |s, i| if let Sound::Synth(s) = s { s.two = Wave::ALL[i] });
                div().flex().flex_col().flex_none().gap(px(8.)).child(one).when(self.all_knobs || s.blend > 0. || s.fm > 0., |d| d.child(two)).into_any_element()
            }
            Sound::Struck(s) => div().flex().flex_wrap().flex_none().w(px(136.)).p(px(3.)).rounded(px(10.)).bg(rgb(ui().slot)).children(Body::ALL.iter().enumerate().map(|(i, b)| {
                choice(format!("body-{i}"), *b == s.body).w(px(65.)).child(b.name()).on_click(set(|s, i| if let Sound::Struck(s) = s { s.body = Body::ALL[i] }, i))
            }).collect::<Vec<_>>()).into_any_element(),
            Sound::Sample(s) => {
                let tape = self.studio.shelf.tape(&s.path);
                let (from, to, color) = (s.start.min(s.end), s.start.max(s.end), themes::dye(c.color));
                let picture = canvas(|_, _, _| (), move |bounds, (), window, _| {
                    let Some(tape) = &tape else { return };
                    let (x, y, w, h): (f32, f32, f32, f32) = (bounds.left().into(), bounds.top().into(), bounds.size.width.into(), bounds.size.height.into());
                    let bars = (w / 3.) as usize;
                    let part = (tape.frames.len() / bars.max(1)).max(1);
                    for (i, slice) in tape.frames.chunks(part).take(bars).enumerate() {
                        // A few looks are enough for a picture this small.
                        let peak = slice.iter().step_by((part / 40).max(1)).fold(0f32, |a, f| a.max(f[0].abs()));
                        let (t, tall) = (i as f32 / bars as f32, (peak * h).clamp(2., h));
                        window.paint_quad(block(x + i as f32 * 3., y + (h - tall) / 2., 2., tall, rgb(if t >= from && t <= to { color } else { ui().faint }), 1.));
                    }
                });
                div().flex().flex_none().items_center().gap(px(12.))
                    .child(div().w(px(220.)).h(px(84.)).p(px(8.)).rounded(px(10.)).bg(rgb(ui().slot)).child(if self.studio.shelf.is_missing(&s.path) { div().text_size(px(12.5)).text_color(rgb(ui().red)).child("The file is missing").into_any_element() } else { picture.size_full().into_any_element() }))
                    .child(div().flex().flex_col().gap(px(6.))
                        .child(choice("whole".into(), s.whole).px(px(10.)).child("Play as drum").on_click(set(|s, _| if let Sound::Sample(s) = s { s.whole = !s.whole }, 0)))
                        .child(choice("reverse".into(), s.reverse).px(px(10.)).child("Backwards").on_click(set(|s, _| if let Sound::Sample(s) = s { s.reverse = !s.reverse }, 0))))
                    .into_any_element()
            }
            Sound::Font(s) => {
                let all = self.studio.shelf.programs(&s.path);
                let now = (s.bank, s.program);
                let name = all.iter().find(|p| (p.0, p.1) == now).map_or("The file is missing".to_string(), |p| p.2.clone());
                word("program", name).bg(rgb(ui().slot)).child(icon("chevron-down", 13., ui().muted)).on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    let entries = all.iter().map(|(b, n, name)| Entry::Do(name.clone().into(), "", (*b, *n) == now, Act::Program(id, *b, *n))).collect();
                    this.open_menu(event.position() + point(px(-20.), px(-500.)), entries, cx);
                })).into_any_element()
            }
            _ => return None,
        })
    }
}
