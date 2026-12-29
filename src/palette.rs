// palette -- the four looks: WinUI's dark and light, and the light blue and dark blue themes of
// Kanban Tasker.  High contrast always takes the system's scheme.

use jflib::ui::theme::{Theme, THEME_DARK, THEME_LIGHT};
use jflib::ui::{Ui, color_mix, consts::*};

/// the names in the preferences and the texts of the settings
pub const THEMES: [(&str, &str); 5] = [
    ("system", "Use system setting"),
    ("dark", "Dark"),
    ("light", "Light"),
    ("lightBlue", "Light blue"),
    ("darkBlue", "Dark blue"),
];

/// a known theme name ("system" for others)
pub fn normalize(theme: &str) -> &'static str {
    THEMES.iter().find(|t| t.0 == theme).map_or("system", |t| t.0)
}

/// the colours of the board, all but `stroke` opaque
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Palette {
    pub page: u32,
    /// a column
    pub surface: u32,
    pub card: u32,
    pub stroke: u32,
    pub text2: u32,
    /// the task editor
    pub editor: u32,
}

// page, surface, card, stroke, secondary text, editor
const LIGHT_BLUE: Palette =
    Palette { page: 0xFFE8F2FA, surface: 0xFFDCEBF6, card: 0xFFF7FBFF, stroke: 0xFFB8CDDF, text2: 0xFF42596E, editor: 0xFFF2F8FC };
const DARK_BLUE: Palette =
    Palette { page: 0xFF122333, surface: 0xFF193348, card: 0xFF23445C, stroke: 0xFF42657F, text2: 0xFFBED0E0, editor: 0xFF223E53 };
const LIGHT_EDITOR: u32 = 0xFFE8EBEF;

/// a translucent colour over an opaque one
pub fn over(bg: u32, c: u32) -> u32 {
    let a = c >> 24;
    color_mix(bg, c | 0xFF00_0000, (a * 256 / 255) as i32) | 0xFF00_0000
}

/// light or dark, and the app theme behind the blue ones
pub fn apply(ui: &mut Ui, theme: &str) {
    let theme = normalize(theme);
    ui.theme_set(match theme {
        "light" | "lightBlue" => 0,
        "dark" | "darkBlue" => 1,
        _ => 2,
    });
    let (mode, p) = match theme {
        "lightBlue" => (THEME_LIGHT, LIGHT_BLUE),
        "darkBlue" => (THEME_DARK, DARK_BLUE),
        _ => {
            ui.clear_theme();
            return;
        }
    };
    let mut th = Theme { name: theme.into(), ..Theme::default() };
    // the library draws dialogs in the background colour; the page is painted by the app
    th.colors[mode][(T_BG / 4) as usize] = Some(p.surface);
    let _ = ui.set_theme(&th); // (only fonts can fail)
}

/// the colours in use now
pub fn current(ui: &Ui, theme: &str) -> Palette {
    if !ui.high_contrast() {
        match normalize(theme) {
            "lightBlue" => return LIGHT_BLUE,
            "darkBlue" => return DARK_BLUE,
            _ => {}
        }
    }
    let page = ui.color(T_BG) | 0xFF00_0000;
    let surface = over(page, ui.color(T_LAYER));
    let editor = if ui.theme_dark() || ui.high_contrast() { over(surface, ui.color(T_LAYER)) } else { LIGHT_EDITOR };
    Palette { page, surface, card: over(surface, ui.color(T_CARD)), stroke: ui.color(T_CARD_STROKE), text2: ui.color(T_TEXT2), editor }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jflib::ui::contrast_ratio;

    #[test]
    fn the_blue_themes_meet_the_text_contrast() {
        for (p, text) in [(LIGHT_BLUE, 0xFF00_0000), (DARK_BLUE, 0xFFFF_FFFF)] {
            for bg in [p.page, p.surface, p.card, p.editor] {
                assert!(contrast_ratio(text, bg) >= 4.5);
                assert!(contrast_ratio(p.text2, bg) >= 4.5);
            }
        }
    }

    #[test]
    fn unknown_themes_follow_the_system() {
        assert_eq!(normalize("unknown"), "system");
        assert_eq!(normalize("darkBlue"), "darkBlue");
    }
}
