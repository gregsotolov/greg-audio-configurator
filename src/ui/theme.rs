//! Windows 11 look: Segoe UI and Segoe Fluent Icons from the system, Windows' own light
//! and dark surface colours, and the user's accent colour.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Theme, vec2};
use std::sync::Arc;

pub const SEMIBOLD: &str = "semibold";

/// Segoe Fluent Icons / Segoe MDL2 Assets code points.
pub mod icon {
    pub const VOLUME: &str = "\u{E767}";
    pub const MUTE: &str = "\u{E74F}";
    pub const MIC: &str = "\u{E720}";
    pub const MIC_OFF: &str = "\u{EC54}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const ADD: &str = "\u{E710}";
    pub const DELETE: &str = "\u{E74D}";
    pub const EDIT: &str = "\u{E70F}";
    pub const UP: &str = "\u{E70E}";
    pub const DOWN: &str = "\u{E70D}";
    pub const LEFT: &str = "\u{E76B}";
    pub const RIGHT: &str = "\u{E76C}";
    pub const CLOSE: &str = "\u{E8BB}";
    pub const MINIMIZE: &str = "\u{E921}";
    pub const PRESETS: &str = "\u{ECA5}";
    pub const DEVICES: &str = "\u{E7F5}";
    pub const RULES: &str = "\u{E945}";
    pub const OPEN: &str = "\u{E8A7}";
    pub const PLAY: &str = "\u{E768}";
    pub const CAPTURE: &str = "\u{E72C}";
    pub const COPY: &str = "\u{E8C8}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const FOLDER: &str = "\u{E838}";
}

#[derive(Clone, Copy)]
pub struct Pal {
    pub dark: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub stroke: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn luminance(c: Color32) -> f32 {
    (0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32) / 255.0
}

/// Mixes `c` toward white (t > 0) or black (t < 0).
pub fn shade(c: Color32, t: f32) -> Color32 {
    let target = if t > 0.0 { 255.0 } else { 0.0 };
    let t = t.abs();
    let m = |v: u8| (v as f32 + (target - v as f32) * t).round() as u8;
    Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
}

pub fn pal(dark: bool, accent: [u8; 3]) -> Pal {
    let mut accent = rgb(accent);
    // Keep the accent readable on the surface in either theme.
    if dark && luminance(accent) < 0.45 {
        accent = shade(accent, 0.35);
    } else if !dark && luminance(accent) > 0.55 {
        accent = shade(accent, -0.35);
    }
    let on_accent = if luminance(accent) > 0.6 { Color32::from_rgb(0x10, 0x10, 0x10) } else { Color32::WHITE };
    if dark {
        Pal {
            dark,
            bg: Color32::from_rgb(0x20, 0x20, 0x20),
            surface: Color32::from_rgb(0x2b, 0x2b, 0x2b),
            surface_hover: Color32::from_rgb(0x33, 0x33, 0x33),
            stroke: Color32::from_rgb(0x3d, 0x3d, 0x3d),
            text: Color32::from_rgb(0xff, 0xff, 0xff),
            muted: Color32::from_rgb(0xa8, 0xa8, 0xa8),
            accent,
            on_accent,
            danger: Color32::from_rgb(0xff, 0x99, 0xa4),
        }
    } else {
        Pal {
            dark,
            bg: Color32::from_rgb(0xf3, 0xf3, 0xf3),
            surface: Color32::from_rgb(0xff, 0xff, 0xff),
            surface_hover: Color32::from_rgb(0xf6, 0xf6, 0xf6),
            stroke: Color32::from_rgb(0xe0, 0xe0, 0xe0),
            text: Color32::from_rgb(0x1a, 0x1a, 0x1a),
            muted: Color32::from_rgb(0x5f, 0x5f, 0x5f),
            accent,
            on_accent,
            danger: Color32::from_rgb(0xc4, 0x2b, 0x1c),
        }
    }
}

fn load_font(names: &[&str]) -> Option<Vec<u8>> {
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    names.iter().find_map(|n| std::fs::read(dir.join("Fonts").join(n)).ok())
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    let mut add = |key: &str, files: &[&str]| -> bool {
        match load_font(files) {
            Some(bytes) => {
                fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            None => false,
        }
    };
    add("regular", &["segoeui.ttf", "arial.ttf", "tahoma.ttf"]);
    let has_semibold = add("semibold", &["seguisb.ttf", "segoeuib.ttf", "arialbd.ttf"]);
    let has_icons = add("icons", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    let has_symbols = add("symbols", &["seguisym.ttf"]);
    let has_mono = add("mono", &["CascadiaMono.ttf", "consola.ttf", "cour.ttf"]);

    let chain = |first: &str| {
        let mut v = vec![first.to_string()];
        if first != "regular" {
            v.push("regular".into());
        }
        if has_icons {
            v.push("icons".into());
        }
        if has_symbols {
            v.push("symbols".into());
        }
        v
    };
    fonts.families.insert(FontFamily::Proportional, chain("regular"));
    fonts.families.insert(FontFamily::Name(SEMIBOLD.into()), chain(if has_semibold { "semibold" } else { "regular" }));
    fonts.families.insert(FontFamily::Monospace, chain(if has_mono { "mono" } else { "regular" }));
    ctx.set_fonts(fonts);
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn install_style(ctx: &egui::Context, accent: [u8; 3]) {
    for (theme, dark) in [(Theme::Light, false), (Theme::Dark, true)] {
        let p = pal(dark, accent);
        ctx.style_mut_of(theme, |s| {
            s.visuals = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
            let v = &mut s.visuals;
            v.panel_fill = p.bg;
            v.window_fill = p.surface;
            v.faint_bg_color = p.surface_hover;
            v.extreme_bg_color = if dark { Color32::from_rgb(0x1c, 0x1c, 0x1c) } else { Color32::WHITE };
            v.window_stroke = Stroke::new(1.0, p.stroke);
            v.window_corner_radius = CornerRadius::same(8);
            v.menu_corner_radius = CornerRadius::same(8);
            v.hyperlink_color = p.accent;
            v.selection.bg_fill = p.accent.gamma_multiply(if dark { 0.55 } else { 0.35 });
            v.selection.stroke = Stroke::new(1.5, p.accent);
            let r = CornerRadius::same(5);
            let w = &mut v.widgets;
            w.noninteractive.bg_fill = p.surface;
            w.noninteractive.weak_bg_fill = p.surface;
            w.noninteractive.bg_stroke = Stroke::new(1.0, p.stroke);
            w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
            w.noninteractive.corner_radius = r;
            let track = if dark { Color32::from_rgb(0x45, 0x45, 0x45) } else { Color32::from_rgb(0xd6, 0xd6, 0xd6) };
            w.inactive.bg_fill = track;
            w.inactive.weak_bg_fill =
                if dark { Color32::from_rgb(0x2f, 0x2f, 0x2f) } else { Color32::from_rgb(0xfb, 0xfb, 0xfb) };
            w.inactive.bg_stroke = Stroke::new(1.0, p.stroke);
            w.inactive.fg_stroke = Stroke::new(1.0, p.text);
            w.inactive.corner_radius = r;
            w.hovered.bg_fill = p.accent;
            w.hovered.weak_bg_fill =
                if dark { Color32::from_rgb(0x38, 0x38, 0x38) } else { Color32::from_rgb(0xf2, 0xf2, 0xf2) };
            w.hovered.bg_stroke = Stroke::new(1.0, shade(p.stroke, if dark { 0.15 } else { -0.12 }));
            w.hovered.fg_stroke = Stroke::new(1.5, p.text);
            w.hovered.corner_radius = r;
            w.hovered.expansion = 0.0;
            w.active.bg_fill = p.accent;
            w.active.weak_bg_fill =
                if dark { Color32::from_rgb(0x27, 0x27, 0x27) } else { Color32::from_rgb(0xea, 0xea, 0xea) };
            w.active.bg_stroke = Stroke::new(1.0, p.accent);
            w.active.fg_stroke = Stroke::new(1.5, p.text);
            w.active.corner_radius = r;
            w.active.expansion = 0.0;
            w.open = w.hovered;

            let sp = &mut s.spacing;
            sp.item_spacing = vec2(8.0, 8.0);
            sp.button_padding = vec2(12.0, 5.0);
            sp.interact_size.y = 30.0;
            sp.slider_width = 180.0;
            sp.combo_width = 240.0;
            sp.icon_width = 18.0;
            sp.icon_spacing = 8.0;
            sp.scroll.bar_width = 6.0;
            s.text_styles = [
                (TextStyle::Heading, semibold(22.0)),
                (TextStyle::Body, FontId::proportional(14.0)),
                (TextStyle::Button, FontId::proportional(14.0)),
                (TextStyle::Small, FontId::proportional(12.0)),
                (TextStyle::Monospace, FontId::monospace(13.0)),
            ]
            .into();
        });
    }
    ctx.set_theme(egui::ThemePreference::System);
}
