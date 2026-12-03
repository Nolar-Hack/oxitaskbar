//! Colour themes (dark and light) + customizable accent colour.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

pub struct Theme {
    pub name: &'static str,
    pub island: &'static str,
    pub panel: &'static str,
    pub text: &'static str,
    pub muted: &'static str,
    pub dim: &'static str,
    pub accent: &'static str,
    pub border: &'static str,
    pub light: bool,
}

pub const THEMES: [Theme; 9] = [
    Theme { name: "Graphite", island: "#14151A", panel: "#17181C", text: "#E8EAED", muted: "#9AA0A6", dim: "#5A5E63", accent: "#D97757", border: "#3C4043", light: false },
    Theme { name: "Rosé Pine", island: "#191724", panel: "#1F1D2E", text: "#E0DEF4", muted: "#908CAA", dim: "#575279", accent: "#EBBCBA", border: "#403D52", light: false },
    Theme { name: "Catppuccin", island: "#181825", panel: "#1E1E2E", text: "#CDD6F4", muted: "#A6ADC8", dim: "#585B70", accent: "#CBA6F7", border: "#45475A", light: false },
    Theme { name: "Nord", island: "#2E3440", panel: "#2E3440", text: "#ECEFF4", muted: "#A9B1C1", dim: "#5E6779", accent: "#88C0D0", border: "#434C5E", light: false },
    Theme { name: "Tokyo Night", island: "#16161E", panel: "#1A1B26", text: "#C0CAF5", muted: "#8F96BD", dim: "#4E5473", accent: "#7AA2F7", border: "#292E42", light: false },
    Theme { name: "Dracula", island: "#21222C", panel: "#282A36", text: "#F8F8F2", muted: "#A4A8C4", dim: "#5A5F7D", accent: "#BD93F9", border: "#44475A", light: false },
    Theme { name: "Gruvbox", island: "#1D2021", panel: "#282828", text: "#EBDBB2", muted: "#A89984", dim: "#665C54", accent: "#FE8019", border: "#3C3836", light: false },
    Theme { name: "Breeze", island: "#1B1E20", panel: "#232629", text: "#FCFCFC", muted: "#A1A9B1", dim: "#5D6266", accent: "#3DAEE9", border: "#3B4045", light: false },
    Theme { name: "Latte (light)", island: "#EFF1F5", panel: "#F5F6F9", text: "#4C4F69", muted: "#6C6F85", dim: "#ACB0BE", accent: "#1E66F5", border: "#CCD0DA", light: true },
];

pub const ACCENTS: [&str; 9] = ["#D97757", "#4CC2FF", "#3DBE7A", "#F472B6", "#A78BFA", "#2DD4BF", "#F2B84B", "#E5484D", "#88C0D0"];

static CUR: AtomicUsize = AtomicUsize::new(0);
static ACC: AtomicUsize = AtomicUsize::new(usize::MAX);

pub fn set_theme(i: usize, accent: Option<usize>) {
    CUR.store(i.min(THEMES.len() - 1), Relaxed);
    ACC.store(accent.filter(|a| *a < ACCENTS.len()).unwrap_or(usize::MAX), Relaxed);
}
pub fn th() -> &'static Theme {
    &THEMES[CUR.load(Relaxed).min(THEMES.len() - 1)]
}
pub fn text() -> &'static str {
    th().text
}
pub fn muted() -> &'static str {
    th().muted
}
pub fn dim() -> &'static str {
    th().dim
}
pub fn island() -> &'static str {
    th().island
}
pub fn panel() -> &'static str {
    th().panel
}
pub fn accent() -> &'static str {
    let a = ACC.load(Relaxed);
    if a < ACCENTS.len() { ACCENTS[a] } else { th().accent }
}
/// colour of hover veils / cards (white on dark, black on light)
pub fn ov() -> &'static str {
    if th().light { "#000000" } else { "#FFFFFF" }
}
/// readable text on the accent colour
pub fn on_accent() -> &'static str {
    let (r, g, b) = crate::gfx::hex(accent());
    if (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000 > 170 { "#1A1A1A" } else { "#FFFFFF" }
}

