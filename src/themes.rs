//! Color themes. They are in `assets/themes.json`.

use std::cell::Cell;
use std::sync::LazyLock;

use serde_json::{Value, json};

macro_rules! palette {
    ($($name:ident),*) => {
        /// The colors that the whole window is drawn with.
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub struct Palette {
            pub dark: bool,
            $(pub $name: u32,)*
        }

        impl Palette {
            fn read(dark: bool, colors: &Value) -> Self {
                Self { dark, $($name: color(&colors[stringify!($name)]).expect("the bundled themes are whole"),)* }
            }
        }
    };
}

palette!(desk, paper, slot, field, tint, ink, muted, faint, accent, red);

pub struct Theme {
    pub name: String,
    pub colors: Palette,
}

pub static ALL: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    let all: Value = serde_json::from_str(include_str!("../assets/themes.json")).expect("themes.json is valid");
    let read = |v: &Value| Theme { name: v["name"].as_str().unwrap_or_default().into(), colors: Palette::read(v["mode"] == "dark", &v["colors"]) };
    all.as_array().into_iter().flatten().map(read).collect()
});

thread_local!(static NOW: Cell<Palette> = Cell::new(ALL[0].colors));

/// The colors of the theme in use.
pub fn ui() -> Palette {
    NOW.get()
}

pub fn set(colors: Palette) {
    NOW.set(colors);
}

/// The chosen theme, or the one that fits the system.
pub fn pick(name: Option<&str>, dark: bool) -> &'static Theme {
    ALL.iter().find(|t| Some(t.name.as_str()) == name).unwrap_or(&ALL[dark as usize])
}

const LIGHT: [u32; 12] = [0xD9482B, 0xD9741A, 0xB98A00, 0x7C8F1F, 0x2C9463, 0x128C9A, 0x2A74D6, 0x5B5BD6, 0x8F47C6, 0xBC3B91, 0xCC3F63, 0x66738A];
const DARK: [u32; 12] = [0xF4795C, 0xF59E52, 0xE6C04F, 0xB5C75A, 0x63CB98, 0x55C5D2, 0x74ACF7, 0x9A9AF7, 0xC08BEE, 0xE67FC2, 0xF07F9C, 0x9DAABF];

/// The color of a sound or a pattern.
pub fn dye(index: u8) -> u32 {
    let all = if ui().dark { &DARK } else { &LIGHT };
    all[index as usize % all.len()]
}

pub const DYES: u8 = LIGHT.len() as u8;

fn color(value: &Value) -> Option<u32> {
    let hex = value.as_str()?.strip_prefix('#')?;
    (hex.len() == 6).then(|| u32::from_str_radix(hex, 16).ok())?
}

/// The same theme for the parts that the component library draws.
pub fn config(theme: &Theme) -> Value {
    let c = theme.colors;
    let hex = |color: u32| format!("#{color:06X}");
    json!({
        "name": theme.name,
        "mode": if c.dark { "dark" } else { "light" },
        "font.size": 14,
        "radius": 8,
        "radius.lg": 12,
        "shadow": false,
        "colors": {
            "background": hex(c.paper), "foreground": hex(c.ink), "border": hex(c.field), "caret": hex(c.accent),
            "input.border": hex(c.field), "ring": hex(c.accent),
            "muted.background": hex(c.slot), "muted.foreground": hex(c.muted),
            "accent.background": hex(c.field), "accent.foreground": hex(c.ink),
            "primary.background": hex(c.accent), "primary.foreground": hex(c.paper),
            "popover.background": hex(c.paper), "popover.foreground": hex(c.ink),
            "selection.background": format!("{}40", hex(c.accent)),
            "scrollbar.background": format!("{}00", hex(c.paper)),
            "scrollbar.thumb.background": hex(c.faint), "scrollbar.thumb.hover.background": hex(c.muted)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(color: u32) -> f32 {
        let part = |shift: u32| {
            let c = (color >> shift & 0xFF) as f32 / 255.;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }

    fn contrast(a: u32, b: u32) -> f32 {
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_theme_is_readable() {
        assert!(!ALL[0].colors.dark && ALL[1].colors.dark);
        for Theme { name, colors: c } in ALL.iter() {
            set(*c);
            let mut pairs = vec![
                ("ink", c.ink, c.paper, 7.), ("ink on field", c.ink, c.field, 7.), ("ink on tint", c.ink, c.tint, 7.), ("muted", c.muted, c.paper, 4.5),
                ("muted on desk", c.muted, c.desk, 4.5), ("muted on slot", c.muted, c.slot, 4.5), ("accent", c.accent, c.paper, 4.5), ("red", c.red, c.paper, 4.5),
            ];
            pairs.extend((0..DYES).map(|i| ("a dye", dye(i), c.paper, 3.)));
            for (what, color, on, least) in pairs {
                let got = contrast(color, on);
                assert!(got >= least, "{name}: {what} #{color:06X} has {got:.2}");
            }
        }
    }
}
