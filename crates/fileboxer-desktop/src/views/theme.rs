use gpui_kit::{App, Hsla, Window, component::Theme, rgb};

/// Uses the colours of the application, light or dark like the system.
pub fn apply(window: Option<&mut Window>, cx: &mut App) {
    Theme::sync_system_appearance(window, cx);
    apply_colors(cx);
}

/// Changes the colours of the components to those of the application.
pub fn apply_colors(cx: &mut App) {
    Theme::update(cx, |theme| {
        let color = |value: u32| Hsla::from(rgb(value));
        let (accent, hover, active) =
            if theme.is_dark() { (0x4A_86D8, 0x5B_93DF, 0x3D_74BD) } else { (0x2F_74D8, 0x25_66C4, 0x1F_58AB) };
        let colors = &mut theme.colors;
        colors.primary = color(accent);
        colors.primary_hover = color(hover);
        colors.primary_active = color(active);
        colors.primary_foreground = color(0xFF_FFFF);
        colors.button_primary = color(accent);
        colors.button_primary_hover = color(hover);
        colors.button_primary_active = color(active);
        colors.button_primary_foreground = color(0xFF_FFFF);
        colors.progress_bar = color(accent);
        colors.ring = color(accent);
        colors.list_active = color(accent).opacity(0.18);
        colors.list_active_border = color(accent);
        colors.list_hover = color(accent).opacity(0.08);
        colors.drop_target = color(accent).opacity(0.3);
        if theme.mode.is_dark() {
            let colors = &mut theme.colors;
            colors.background = color(0x1E_2127);
            colors.title_bar = color(0x18_1B20);
            colors.tab_bar = color(0x18_1B20);
            colors.tab_active = color(0x1E_2127);
            colors.popover = color(0x25_2930);
            colors.border = color(0x3A_414C);
            colors.input = color(0x4A_525F);
            colors.title_bar_border = color(0x3A_414C);
        }
    });
}
