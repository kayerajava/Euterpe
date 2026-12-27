//! The parts that every view is built from.

use std::cell::Cell;
use std::rc::Rc;

use euterpe_engine::{Knob, Note, Unit};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::themes::ui;

/// Where something was drawn, for the mouse to find it again.
pub type Place = Rc<Cell<Bounds<Pixels>>>;

pub fn icon(name: &'static str, size: f32, color: u32) -> Svg {
    svg().path(SharedString::from(format!("euterpe/{name}.svg"))).size(px(size)).flex_none().text_color(rgb(color))
}

/// A color that lets through what is behind it.
pub fn dim(color: u32, alpha: f32) -> Rgba {
    rgba(color << 8 | (alpha * 255.) as u32)
}

/// One color on the way to another.
pub fn between(a: u32, b: u32, part: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |all, shift| {
        let (a, b) = ((a >> shift & 255) as f32, (b >> shift & 255) as f32);
        all | ((a + (b - a) * part) as u32) << shift
    })
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

pub fn button(id: impl Into<ElementId>, glyph: Svg, hint: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.))
        .rounded(px(9.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(ui().field)))
        .child(glyph)
        .tooltip(tip(hint))
}

/// A button with words on it.
pub fn word(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(32.))
        .px(px(12.))
        .rounded(px(9.))
        .cursor_pointer()
        .text_size(px(13.))
        .hover(|s| s.bg(rgb(ui().field)))
        .child(text.into())
}

/// A few choices of which one is in use.
pub fn switch(id: &'static str, names: &[&'static str], at: usize, pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> Div {
    let pick = Rc::new(pick);
    div().flex().flex_none().p(px(3.)).rounded(px(10.)).bg(rgb(ui().slot)).children(names.iter().enumerate().map(|(i, name)| {
        let pick = pick.clone();
        div()
            .id((id, i))
            .flex()
            .items_center()
            .h(px(26.))
            .px(px(12.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(13.))
            .map(|d| if i == at { d.bg(rgb(ui().accent)).text_color(rgb(ui().paper)).font_weight(FontWeight::SEMIBOLD) } else { d.text_color(rgb(ui().muted)).hover(|s| s.text_color(rgb(ui().ink))) })
            .child(*name)
            .on_click(move |_, window, cx| pick(i, window, cx))
    }).collect::<Vec<_>>())
}

pub fn text(window: &mut Window, cx: &mut App, words: impl Into<SharedString>, at: Point<Pixels>, size: f32, color: impl Into<Hsla>, bold: bool) -> f32 {
    let words = words.into();
    let mut font = font("Inter");
    if bold {
        font.weight = FontWeight::SEMIBOLD;
    }
    let run = TextRun { len: words.len(), font, color: color.into(), background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(words, px(size), &[run], None);
    let _ = line.paint(at, px(size * 1.3), TextAlign::Left, None, window, cx);
    line.width().into()
}

pub fn block(x: f32, y: f32, w: f32, h: f32, color: impl Into<Background>, round: f32) -> PaintQuad {
    fill(Bounds::new(point(px(x), px(y)), size(px(w.max(0.)), px(h.max(0.)))), color).corner_radii(px(round.min(w / 2.).min(h / 2.).max(0.)))
}

/// Nothing is drawn outside of this.
pub fn clip(bounds: Bounds<Pixels>) -> ContentMask<Pixels> {
    ContentMask { bounds }
}

/// Part of a ring, from one angle to another in turns. Zero is at the bottom.
fn arc(center: Point<Pixels>, radius: f32, from: f32, to: f32, width: f32, color: u32, window: &mut Window) {
    let on = |turn: f32| {
        let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
        center + point(px(-sin * radius), px(cos * radius))
    };
    let (from, to) = (from.min(to), from.max(to));
    if to - from < 0.004 {
        return;
    }
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(on(from));
    path.arc_to(point(px(radius), px(radius)), px(0.), to - from > 0.5, true, on(to));
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(color));
    }
}

/// The face of a knob. `place` is from 0 to 1.
pub fn dial(place: f32, unit: Unit, size: f32, color: u32) -> impl IntoElement {
    let (rail, face, mark) = (ui().field, ui().slot, ui().ink);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let center = bounds.center();
            let (r, on) = (size / 2. - 2.5, |p: f32| 0.125 + p * 0.75);
            let middle = matches!(unit, Unit::Around | Unit::Semitones | Unit::Decibels);
            arc(center, r, on(0.), on(1.), 3.5, rail, window);
            arc(center, r, on(if middle { 0.5 } else { 0. }), on(place), 3.5, color, window);
            let (x, y): (f32, f32) = (center.x.into(), center.y.into());
            let inner = r - 5.5;
            window.paint_quad(block(x - inner, y - inner, inner * 2., inner * 2., rgb(face), inner));
            let (sin, cos) = (on(place) * std::f32::consts::TAU).sin_cos();
            let (from, to) = (inner * 0.35, inner * 0.85);
            let mut path = PathBuilder::stroke(px(2.));
            path.move_to(center + point(px(-sin * from), px(cos * from)));
            path.line_to(center + point(px(-sin * to), px(cos * to)));
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(mark));
            }
        },
    )
    .size(px(size))
}

pub fn knob_place(knob: &Knob, value: f32) -> f32 {
    knob.place(value)
}

/// Notes as small lines, high ones on top. `len` ticks fill the width once.
pub fn small_notes(notes: &[Note], len: u32, area: Bounds<Pixels>, color: Rgba, window: &mut Window) {
    let (Some(low), Some(high)) = (notes.iter().map(|n| n.key).min(), notes.iter().map(|n| n.key).max()) else { return };
    let (x, y, w, h): (f32, f32, f32, f32) = (area.origin.x.into(), area.origin.y.into(), area.size.width.into(), area.size.height.into());
    // Few keys do not spread over the whole height.
    let span = (high - low).max(6) as f32 + 1.;
    let line = (h / span).clamp(1.5, 5.);
    let lift = (span - 1. - (high - low) as f32) / 2.;
    for note in notes {
        let left = note.at as f32 / len as f32 * w;
        let wide = (note.len as f32 / len as f32 * w - 1.).max(2.);
        let top = (high as f32 - note.key as f32 + lift) / span * h;
        window.paint_quad(block(x + left, y + top, wide.min(w - left), line, color, 1.));
    }
}

/// The mark: steps that build an E, one of them picked.
pub fn mark(size: f32) -> impl IntoElement {
    let cell = size * 0.28;
    div().relative().size(px(size)).flex_none().children((0..9).filter(|i| *i != 5).map(move |i| {
        div()
            .absolute()
            .left(px((i % 3) as f32 * size * 0.36))
            .top(px((i / 3) as f32 * size * 0.36))
            .size(px(cell))
            .rounded(px(cell * 0.29))
            .bg(rgb(if i == 4 { ui().ink } else { ui().accent }))
    }))
}
