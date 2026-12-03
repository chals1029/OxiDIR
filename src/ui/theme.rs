use gpui::{
    Background, BoxShadow, Rgba, WindowBackgroundAppearance, linear_color_stop, linear_gradient,
    point, px, rgba,
};

use crate::config::AppTheme;

pub fn window_background(theme: AppTheme) -> WindowBackgroundAppearance {
    match theme {
        AppTheme::ObsidianGlass | AppTheme::MidnightSlate | AppTheme::FrostedLight => {
            WindowBackgroundAppearance::Blurred
        }
        AppTheme::PureBlack => WindowBackgroundAppearance::Opaque,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeColors {
    pub root_bg_top: Rgba,
    pub root_bg_bottom: Rgba,
    pub panel_bg: Rgba,
    pub list_bg: Rgba,
    pub status_bg: Rgba,
    pub surface_elevated: Rgba,
    pub surface_hover: Rgba,
    pub surface_active: Rgba,
    pub surface_selected: Rgba,
    pub surface_subtle: Rgba,
    pub inset_bg: Rgba,
    pub inset_border: Rgba,
    pub header_wash: Rgba,
    pub tile_bg: Rgba,
    pub pill_active_top: Rgba,
    pub pill_active_bottom: Rgba,
    pub shadow_color: Rgba,
    pub border_hairline: Rgba,
    pub border_strong: Rgba,
    pub glass_rim: Rgba,
    pub glass_rim_soft: Rgba,
    pub glass_sheen_top: Rgba,
    pub glass_sheen_bottom: Rgba,
    pub glass_pill_top: Rgba,
    pub glass_pill_bottom: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub accent_primary: Rgba,
    pub accent_secondary: Rgba,
    pub accent_wash: Rgba,
    pub cta_bg: Rgba,
    pub cta_hover: Rgba,
    pub cta_text: Rgba,
    pub danger: Rgba,
    pub danger_wash: Rgba,
    pub success: Rgba,
    pub close_hover_bg: Rgba,
    pub is_light: bool,
}

impl ThemeColors {
    pub fn for_theme(theme: AppTheme) -> Self {
        match theme {
            AppTheme::ObsidianGlass => Self::obsidian_glass(),
            AppTheme::MidnightSlate => Self::midnight_slate(),
            AppTheme::PureBlack => Self::pure_black(),
            AppTheme::FrostedLight => Self::frosted_light(),
        }
    }

    pub fn obsidian_glass() -> Self {
        Self {
            root_bg_top: rgba(0x131317C4),
            root_bg_bottom: rgba(0x050507D6),
            panel_bg: rgba(0x0B0B0DA8),
            list_bg: rgba(0x070709C8),
            status_bg: rgba(0x06060896),
            surface_elevated: rgba(0x101013F0),
            surface_hover: rgba(0xFFFFFF16),
            surface_active: rgba(0xFFFFFF24),
            surface_selected: rgba(0xFFFFFF1F),
            surface_subtle: rgba(0xFFFFFF0E),
            inset_bg: rgba(0x05050794),
            inset_border: rgba(0xFFFFFF1A),
            header_wash: rgba(0xFFFFFF0A),
            tile_bg: rgba(0xFFFFFF0D),
            pill_active_top: rgba(0xFFFFFF28),
            pill_active_bottom: rgba(0xFFFFFF14),
            shadow_color: rgba(0x0000005C),
            border_hairline: rgba(0xFFFFFF18),
            border_strong: rgba(0xFFFFFF42),
            glass_rim: rgba(0xFFFFFF22),
            glass_rim_soft: rgba(0xFFFFFF14),
            glass_sheen_top: rgba(0x151519A6),
            glass_sheen_bottom: rgba(0x070709BA),
            glass_pill_top: rgba(0x18181CC2),
            glass_pill_bottom: rgba(0x0B0B0DD0),
            text_primary: rgba(0xFAFAFAFF),
            text_secondary: rgba(0xDCDCE0FF),
            text_muted: rgba(0xA4A4AEFF),
            accent_primary: rgba(0xFFFFFFFF),
            accent_secondary: rgba(0xE4E4E7FF),
            accent_wash: rgba(0xFFFFFF1C),
            cta_bg: rgba(0xF4F4F5FF),
            cta_hover: rgba(0xFFFFFFFF),
            cta_text: rgba(0x0A0A0BFF),
            danger: rgba(0xF87171FF),
            danger_wash: rgba(0xF8717128),
            success: rgba(0xE4E4E7FF),
            close_hover_bg: rgba(0xDC2626E6),
            is_light: false,
        }
    }

    pub fn midnight_slate() -> Self {
        Self {
            root_bg_top: rgba(0x0F1722DC),
            root_bg_bottom: rgba(0x090E16EC),
            panel_bg: rgba(0x111926CC),
            list_bg: rgba(0x0B111BD8),
            status_bg: rgba(0x080D15C8),
            surface_elevated: rgba(0x141E2DF2),
            surface_hover: rgba(0x7CE4FF16),
            surface_active: rgba(0x7CE4FF24),
            surface_selected: rgba(0x58B8FF22),
            surface_subtle: rgba(0xE2E8F00E),
            inset_bg: rgba(0x070C13A8),
            inset_border: rgba(0x7CE4FF22),
            header_wash: rgba(0x94A3B80D),
            tile_bg: rgba(0x172233B8),
            pill_active_top: rgba(0x7CE4FF2C),
            pill_active_bottom: rgba(0x58B8FF16),
            shadow_color: rgba(0x02060D70),
            border_hairline: rgba(0x94A3B81F),
            border_strong: rgba(0x7CE4FF58),
            glass_rim: rgba(0x94A3B828),
            glass_rim_soft: rgba(0x94A3B818),
            glass_sheen_top: rgba(0x152030B8),
            glass_sheen_bottom: rgba(0x0B111CC8),
            glass_pill_top: rgba(0x192638CC),
            glass_pill_bottom: rgba(0x0E1623D8),
            text_primary: rgba(0xF1F5F9FF),
            text_secondary: rgba(0xCBD5E1FF),
            text_muted: rgba(0x8B9BB2FF),
            accent_primary: rgba(0x7CE4FFFF),
            accent_secondary: rgba(0x58B8FFFF),
            accent_wash: rgba(0x58B8FF24),
            cta_bg: rgba(0x7CE4FFFF),
            cta_hover: rgba(0xA5EEFFFF),
            cta_text: rgba(0x071019FF),
            danger: rgba(0xF87171FF),
            danger_wash: rgba(0xF8717128),
            success: rgba(0x34D399FF),
            close_hover_bg: rgba(0xDC2626E6),
            is_light: false,
        }
    }

    pub fn pure_black() -> Self {
        Self {
            root_bg_top: rgba(0x000000FF),
            root_bg_bottom: rgba(0x000000FF),
            panel_bg: rgba(0x050506FF),
            list_bg: rgba(0x000000FF),
            status_bg: rgba(0x030304FF),
            surface_elevated: rgba(0x0C0C0EFF),
            surface_hover: rgba(0xFFFFFF14),
            surface_active: rgba(0xFFFFFF22),
            surface_selected: rgba(0xFFFFFF1C),
            surface_subtle: rgba(0xFFFFFF0C),
            inset_bg: rgba(0x08080AFF),
            inset_border: rgba(0xFFFFFF20),
            header_wash: rgba(0xFFFFFF08),
            tile_bg: rgba(0x0A0A0CFF),
            pill_active_top: rgba(0xFFFFFF26),
            pill_active_bottom: rgba(0xFFFFFF14),
            shadow_color: rgba(0x00000000),
            border_hairline: rgba(0xFFFFFF1E),
            border_strong: rgba(0xFFFFFF4D),
            glass_rim: rgba(0xFFFFFF26),
            glass_rim_soft: rgba(0xFFFFFF16),
            glass_sheen_top: rgba(0x08080AFF),
            glass_sheen_bottom: rgba(0x000000FF),
            glass_pill_top: rgba(0x101013FF),
            glass_pill_bottom: rgba(0x08080AFF),
            text_primary: rgba(0xFFFFFFFF),
            text_secondary: rgba(0xD4D4D8FF),
            text_muted: rgba(0x8E8E98FF),
            accent_primary: rgba(0xFFFFFFFF),
            accent_secondary: rgba(0xD4D4D8FF),
            accent_wash: rgba(0xFFFFFF1A),
            cta_bg: rgba(0xFFFFFFFF),
            cta_hover: rgba(0xE4E4E7FF),
            cta_text: rgba(0x000000FF),
            danger: rgba(0xF87171FF),
            danger_wash: rgba(0xF8717128),
            success: rgba(0x4ADE80FF),
            close_hover_bg: rgba(0xDC2626E6),
            is_light: false,
        }
    }

    pub fn frosted_light() -> Self {
        Self {
            root_bg_top: rgba(0xF4F5F7D8),
            root_bg_bottom: rgba(0xE8EAEEEC),
            panel_bg: rgba(0xFFFFFFBF),
            list_bg: rgba(0xFBFBFCDA),
            status_bg: rgba(0xF1F3F6D4),
            surface_elevated: rgba(0xFFFFFFF5),
            surface_hover: rgba(0x11131810),
            surface_active: rgba(0x1113181A),
            surface_selected: rgba(0x0284C71C),
            surface_subtle: rgba(0x11131808),
            inset_bg: rgba(0xF1F3F6CC),
            inset_border: rgba(0x1113181A),
            header_wash: rgba(0x11131808),
            tile_bg: rgba(0xFFFFFFAA),
            pill_active_top: rgba(0xFFFFFFF2),
            pill_active_bottom: rgba(0xEFF2F6E6),
            shadow_color: rgba(0x1113181C),
            border_hairline: rgba(0x11131816),
            border_strong: rgba(0x11131838),
            glass_rim: rgba(0xFFFFFFCC),
            glass_rim_soft: rgba(0x11131814),
            glass_sheen_top: rgba(0xFFFFFFCC),
            glass_sheen_bottom: rgba(0xF4F6F9BF),
            glass_pill_top: rgba(0xFFFFFFE0),
            glass_pill_bottom: rgba(0xF3F5F8D0),
            text_primary: rgba(0x111318FF),
            text_secondary: rgba(0x374151FF),
            text_muted: rgba(0x6B7280FF),
            accent_primary: rgba(0x0284C7FF),
            accent_secondary: rgba(0x0369A1FF),
            accent_wash: rgba(0x0284C71A),
            cta_bg: rgba(0x111318FF),
            cta_hover: rgba(0x1F2937FF),
            cta_text: rgba(0xFFFFFFFF),
            danger: rgba(0xDC2626FF),
            danger_wash: rgba(0xDC26261A),
            success: rgba(0x059669FF),
            close_hover_bg: rgba(0xDC2626E6),
            is_light: true,
        }
    }

    pub fn root_bg(&self) -> Background {
        linear_gradient(
            145.0,
            linear_color_stop(self.root_bg_top, 0.0),
            linear_color_stop(self.root_bg_bottom, 1.0),
        )
    }

    pub fn glass_panel_bg(&self) -> Background {
        linear_gradient(
            160.0,
            linear_color_stop(self.glass_sheen_top, 0.0),
            linear_color_stop(self.glass_sheen_bottom, 1.0),
        )
    }

    pub fn glass_capsule_bg(&self) -> Background {
        linear_gradient(
            180.0,
            linear_color_stop(self.glass_pill_top, 0.0),
            linear_color_stop(self.glass_pill_bottom, 1.0),
        )
    }

    pub fn glass_active_pill_bg(&self) -> Background {
        linear_gradient(
            180.0,
            linear_color_stop(self.pill_active_top, 0.0),
            linear_color_stop(self.pill_active_bottom, 1.0),
        )
    }

    pub fn glass_shadow(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.shadow_color.into(),
            offset: point(px(0.0), px(6.0)),
            blur_radius: px(18.0),
            spread_radius: px(0.0),
        }]
    }

    pub fn pill_shadow(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.shadow_color.into(),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(8.0),
            spread_radius: px(0.0),
        }]
    }
}
