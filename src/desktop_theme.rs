//! Semantic palettes shared by custom elements and GPUI components.
//! Palette lookup stays on the rendering thread; it never locks or does I/O.
use crate::appearance::ThemeChoice;
use gpui::{App, rgb, rgba};
use gpui_component::{Theme, ThemeMode};
use std::cell::Cell;

#[derive(Clone, Copy)]
pub struct Palette {
    pub chrome: u32,
    pub surface: u32,
    pub bg: u32,
    pub input_bg: u32,
    pub panel: u32,
    pub control: u32,
    pub hover: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    pub inspector_line: u32,
    pub inspector_muted: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub selected: u32,
    pub selected_hover: u32,
    pub selection: u32,
    pub search_text: u32,
    pub search_bg: u32,
    pub filter_active_border: u32,
    pub filter_active_bg: u32,
    pub remote_text: u32,
    pub remote_bg: u32,
    pub added: u32,
    pub removed: u32,
    pub added_bg: u32,
    pub removed_bg: u32,
    pub added_highlight: u32,
    pub removed_highlight: u32,
    pub syntax_colors: [u32; 19],
    pub colors: [u32; 10],
    pub on_accent: u32,
    pub path_bg: u32,
    pub pending_line: u32,
    pub scroll_thumb: u32,
    pub pending_bg: u32,
    pub pending_selected: u32,
    pub warning: u32,
    pub success: u32,
    pub caution: u32,
    pub danger: u32,
    pub primary_active: u32,
}

pub const DARK: Palette = Palette {
    chrome: 0x20222b,
    surface: 0x2b2c33,
    bg: 0x1c1d22,
    input_bg: 0x17181d,
    panel: 0x222329,
    control: 0x303139,
    hover: 0x30323b,
    line: 0x3c3d46,
    text: 0xf2f2f5,
    muted: 0xb2b3c0,
    inspector_line: 0x33343c,
    inspector_muted: 0xacafbe,
    accent: 0xff9c58,
    accent_hover: 0xffb57c,
    selected: 0x42322c,
    selected_hover: 0x503c31,
    selection: 0xff9a543f,
    search_text: 0xffc794,
    search_bg: 0xec99464d,
    filter_active_border: 0xb87346,
    filter_active_bg: 0x392d29,
    remote_text: 0x95c8ff,
    remote_bg: 0x23384e,
    added: 0x78ddac,
    removed: 0xff979d,
    added_bg: 0x172f29,
    removed_bg: 0x382228,
    added_highlight: 0x41c78244,
    removed_highlight: 0xf5647544,
    on_accent: 0x281609,
    path_bg: 0x704932,
    pending_line: 0xaa744e,
    scroll_thumb: 0x616471,
    pending_bg: 0x2b2525,
    pending_selected: 0x48332a,
    warning: 0xffc16f,
    success: 0x72dba4,
    caution: 0xe7c168,
    danger: 0xff858e,
    primary_active: 0xe58a45,
    syntax_colors: [
        0x9ca7b9, 0xa9dc9b, 0xd3a5fa, 0x9fd3ff, 0x69d6ca, 0xf6bc88, 0x9cceff, 0xb1d8ff, 0xe6d8ce,
        0xc8bfca, 0xe8e8f0, 0xffaa97, 0xf7df9e, 0xffe1ac, 0xb7adff, 0xeaeaf4, 0x8ec6ff, 0x98cbff,
        0xbbe6a7,
    ],
    colors: [
        0xff9c58, 0x68c6f7, 0xb79afa, 0x6dd7ac, 0xf68fa7, 0xeac774, 0x8ea8ff, 0x52d5cc, 0xeb9ced,
        0xc1c7d8,
    ],
};

pub const LIGHT: Palette = Palette {
    chrome: 0xdce1ed,
    surface: 0xffffff,
    bg: 0xf8f9fc,
    input_bg: 0xffffff,
    panel: 0xf1f2f7,
    control: 0xe9ebf2,
    hover: 0xe9ecf4,
    line: 0xd6d8e1,
    text: 0x202129,
    muted: 0x565a69,
    inspector_line: 0xe1e3ec,
    inspector_muted: 0x585c6b,
    accent: 0xac430a,
    accent_hover: 0x923607,
    selected: 0xf6e6db,
    selected_hover: 0xf4dac8,
    selection: 0xe67c383a,
    search_text: 0x8a380a,
    search_bg: 0xf2ae605c,
    filter_active_border: 0xba6028,
    filter_active_bg: 0xfdf0e7,
    remote_text: 0x215f9e,
    remote_bg: 0xe2effc,
    added: 0x126942,
    removed: 0xb12d44,
    added_bg: 0xe4f6ec,
    removed_bg: 0xfdebee,
    added_highlight: 0x40be7044,
    removed_highlight: 0xee677544,
    on_accent: 0xffffff,
    path_bg: 0xf4c59e,
    pending_line: 0xd89360,
    scroll_thumb: 0xa0a5b4,
    pending_bg: 0xfef4ec,
    pending_selected: 0xf6e1d1,
    warning: 0x8b5109,
    success: 0x116942,
    caution: 0x766317,
    danger: 0xb72942,
    primary_active: 0x823208,
    syntax_colors: [
        0x626777, 0x256138, 0x79319e, 0x125686, 0x006764, 0x904721, 0x105891, 0x325d90, 0x524b43,
        0x5b5360, 0x202129, 0x9a3f39, 0x75520c, 0x78570c, 0x5f46a2, 0x292724, 0x14627f, 0x14627f,
        0x38683b,
    ],
    colors: [
        0xbc510e, 0x0876a1, 0x7f52b5, 0x19825c, 0xb83c62, 0x96650a, 0x4562c1, 0x087976, 0xa34294,
        0x596982,
    ],
};

thread_local! { static THEME: Cell<ThemeChoice> = const { Cell::new(ThemeChoice::Dark) }; }

#[inline]
pub fn current_theme() -> ThemeChoice {
    THEME.get()
}

#[inline]
pub fn palette() -> &'static Palette {
    match current_theme() {
        ThemeChoice::Dark => &DARK,
        ThemeChoice::Light => &LIGHT,
    }
}

pub fn apply(choice: ThemeChoice, cx: &mut App) {
    THEME.set(choice);
    Theme::change(
        if choice == ThemeChoice::Light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
    let p = palette();
    let theme = Theme::global_mut(cx);
    theme.background = rgb(p.bg).into();
    theme.foreground = rgb(p.text).into();
    theme.border = rgb(p.line).into();
    theme.input = rgb(p.line).into();
    theme.caret = rgb(p.accent).into();
    theme.ring = rgb(p.accent).into();
    theme.selection = rgba(p.selection).into();
    theme.primary = rgb(p.accent).into();
    theme.primary_hover = rgb(p.accent_hover).into();
    theme.primary_active = rgb(p.primary_active).into();
    theme.primary_foreground = rgb(p.on_accent).into();
    theme.accent = rgb(p.selected).into();
    theme.accent_foreground = rgb(p.accent_hover).into();
    theme.secondary = rgb(p.control).into();
    theme.secondary_hover = rgb(p.hover).into();
    theme.secondary_active = rgb(p.selected).into();
    theme.secondary_foreground = rgb(p.text).into();
    theme.muted = rgb(p.control).into();
    theme.muted_foreground = rgb(p.muted).into();
    theme.popover = rgb(p.surface).into();
    theme.popover_foreground = rgb(p.text).into();
    theme.scrollbar = rgb(p.bg).into();
    theme.scrollbar_thumb = rgb(p.scroll_thumb).into();
    theme.scrollbar_thumb_hover = rgb(p.accent).into();
    theme.list = rgb(p.bg).into();
    theme.list_hover = rgb(p.hover).into();
    theme.list_active = rgb(p.selected).into();
    theme.list_active_border = rgb(p.accent).into();
    theme.title_bar = rgb(p.chrome).into();
    theme.title_bar_border = rgb(p.line).into();
    theme.link = rgb(p.accent).into();
    theme.link_hover = rgb(p.accent_hover).into();
    theme.link_active = rgb(p.accent).into();
    theme.switch = rgb(p.line).into();
    theme.switch_thumb = rgb(0xffffff).into();
    // Code-editor inputs have their own surface, separate from normal inputs.
    let editor = &mut std::sync::Arc::make_mut(&mut theme.highlight_theme).style;
    editor.editor_background = Some(rgb(p.input_bg).into());
    editor.editor_foreground = Some(rgb(p.text).into());
    editor.editor_active_line = Some(rgb(p.hover).into());
    editor.editor_line_number = Some(rgb(p.muted).into());
    editor.editor_active_line_number = Some(rgb(p.accent).into());
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: u32) -> f64 {
        let channel = |shift: u32| {
            let c = ((color >> shift) & 255u32) as f64 / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        channel(16) * 0.2126 + channel(8) * 0.7152 + channel(0) * 0.0722
    }

    fn contrast(foreground: u32, background: u32) -> f64 {
        let (a, b) = (luminance(foreground), luminance(background));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn light_text_and_statuses_remain_readable_on_their_surfaces() {
        assert_readable(LIGHT);
    }

    #[test]
    fn dark_text_and_syntax_remain_readable_on_their_surfaces() {
        assert_readable(DARK);
    }

    fn assert_readable(p: Palette) {
        for background in [
            p.bg,
            p.input_bg,
            p.panel,
            p.control,
            p.hover,
            p.selected,
            p.pending_bg,
            p.pending_selected,
        ] {
            for foreground in [
                p.text,
                p.muted,
                p.inspector_muted,
                p.accent,
                p.added,
                p.removed,
                p.warning,
            ] {
                assert!(
                    contrast(foreground, background) >= 4.5,
                    "{foreground:06x} on {background:06x}"
                );
            }
        }
        assert!(contrast(p.on_accent, p.accent) >= 4.5);
        assert!(contrast(p.remote_text, p.remote_bg) >= 4.5);
        for foreground in p.syntax_colors {
            for background in [p.bg, p.added_bg, p.removed_bg] {
                assert!(
                    contrast(foreground, background) >= 4.5,
                    "syntax {foreground:06x} on {background:06x}"
                );
            }
        }
    }
}
