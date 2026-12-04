use std::borrow::Cow;

use anyhow::Result;
use oxidir::fs::IconCategory;
use gpui::{AssetSource, Rgba, SharedString, rgba};

use crate::config::IconStyle;
use crate::ui::theme::ThemeColors;

pub const LOGO_ASSET_PATH: &str = "assets/chalzfiles-logo.png";
static LOGO_BYTES: &[u8] = include_bytes!("../../assets/chalzfiles-logo.png");

pub struct ChalzAssetSource;

impl AssetSource for ChalzAssetSource {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO_ASSET_PATH {
            return Ok(Some(Cow::Borrowed(LOGO_BYTES)));
        }
        Ok(svg_bytes(path).map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

pub fn category_icon_path(category: IconCategory) -> &'static str {
    match category {
        IconCategory::Folder => "icons/cat-folder.svg",
        IconCategory::Code => "icons/cat-code.svg",
        IconCategory::Config => "icons/cat-config.svg",
        IconCategory::Document => "icons/cat-document.svg",
        IconCategory::Image => "icons/cat-image.svg",
        IconCategory::Video => "icons/cat-video.svg",
        IconCategory::Audio => "icons/cat-audio.svg",
        IconCategory::Archive => "icons/cat-archive.svg",
        IconCategory::Executable => "icons/cat-executable.svg",
        IconCategory::Default => "icons/cat-default.svg",
    }
}

pub fn category_icon_color(category: IconCategory, style: IconStyle, t: &ThemeColors) -> Rgba {
    if style == IconStyle::Monochrome {
        return match category {
            IconCategory::Folder | IconCategory::Document | IconCategory::Executable => {
                t.text_primary
            }
            _ => t.text_secondary,
        };
    }

    if t.is_light {
        match category {
            IconCategory::Folder => rgba(0xD97706FF),
            IconCategory::Image => rgba(0x059669FF),
            IconCategory::Video => rgba(0xE11D48FF),
            IconCategory::Audio => rgba(0x0D9488FF),
            IconCategory::Code => rgba(0x0284C7FF),
            IconCategory::Config => rgba(0x475569FF),
            IconCategory::Document => rgba(0x2563EBFF),
            IconCategory::Archive => rgba(0xCA8A04FF),
            IconCategory::Executable => rgba(0xEA580CFF),
            IconCategory::Default => rgba(0x52525BFF),
        }
    } else {
        match category {
            IconCategory::Folder => rgba(0xF5B942FF),
            IconCategory::Image => rgba(0x34D399FF),
            IconCategory::Video => rgba(0xFB7185FF),
            IconCategory::Audio => rgba(0x2DD4BFFF),
            IconCategory::Code => rgba(0x38BDF8FF),
            IconCategory::Config => rgba(0x94A3B8FF),
            IconCategory::Document => rgba(0x60A5FAFF),
            IconCategory::Archive => rgba(0xFBBF24FF),
            IconCategory::Executable => rgba(0xFB923CFF),
            IconCategory::Default => rgba(0xA1A1AAFF),
        }
    }
}

pub fn sidebar_icon_color(id: &str, style: IconStyle, is_active: bool, t: &ThemeColors) -> Rgba {
    if style == IconStyle::Monochrome {
        return if is_active {
            t.text_primary
        } else {
            t.text_secondary
        };
    }

    if t.is_light {
        match id {
            "home" => rgba(0xEA580CFF),
            "desktop" => rgba(0x0284C7FF),
            "downloads" => rgba(0x059669FF),
            "documents" => rgba(0x2563EBFF),
            "pictures" => rgba(0xDB2777FF),
            "music" => rgba(0x0D9488FF),
            "videos" => rgba(0xE11D48FF),
            "profile" => rgba(0x0284C7FF),
            "onedrive" => rgba(0x0369A1FF),
            _ => t.text_secondary,
        }
    } else {
        match id {
            "home" => rgba(0xFB923CFF),
            "desktop" => rgba(0x38BDF8FF),
            "downloads" => rgba(0x34D399FF),
            "documents" => rgba(0x60A5FAFF),
            "pictures" => rgba(0xF472B6FF),
            "music" => rgba(0x2DD4BFFF),
            "videos" => rgba(0xFB7185FF),
            "profile" => rgba(0x38BDF8FF),
            "onedrive" => rgba(0x0EA5E9FF),
            _ => t.text_secondary,
        }
    }
}

pub fn known_folder_icon_path(id: &str) -> &'static str {
    match id {
        "desktop" => "icons/desktop.svg",
        "downloads" => "icons/downloads.svg",
        "documents" => "icons/documents.svg",
        "pictures" => "icons/pictures.svg",
        "music" => "icons/music.svg",
        "videos" => "icons/videos.svg",
        _ => "icons/cat-folder.svg",
    }
}

pub fn favorite_star_color(is_pinned: bool, style: IconStyle, t: &ThemeColors) -> Rgba {
    if style == IconStyle::Monochrome {
        return if is_pinned {
            t.text_primary
        } else {
            t.text_secondary
        };
    }

    if is_pinned {
        if t.is_light {
            rgba(0xD97706FF)
        } else {
            rgba(0xFBBF24FF)
        }
    } else if t.is_light {
        rgba(0x0284C7FF)
    } else {
        rgba(0x38BDF8FF)
    }
}

fn svg_bytes(path: &str) -> Option<&'static [u8]> {
    let s: &'static [u8] = match path {
        // Window & chrome controls
        "icons/sidebar.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2.5" width="12" height="11" rx="2"/><line x1="6" y1="2.5" x2="6" y2="13.5"/></svg>"##,
        "icons/panel-right.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2.5" width="12" height="11" rx="2"/><line x1="10" y1="2.5" x2="10" y2="13.5"/></svg>"##,
        "icons/columns.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2.5" width="12" height="11" rx="2"/><line x1="8" y1="2.5" x2="8" y2="13.5"/></svg>"##,
        "icons/plus.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.5" stroke-linecap="round"><line x1="8" y1="3" x2="8" y2="13"/><line x1="3" y1="8" x2="13" y2="8"/></svg>"##,
        "icons/plus-square.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2.2" y="2.2" width="11.6" height="11.6" rx="2.2"/><line x1="8" y1="5" x2="8" y2="11"/><line x1="5" y1="8" x2="11" y2="8"/></svg>"##,
        "icons/close.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.5" stroke-linecap="round"><line x1="4" y1="4" x2="12" y2="12"/><line x1="12" y1="4" x2="4" y2="12"/></svg>"##,
        "icons/minimize.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round"><line x1="3.5" y1="8.5" x2="12.5" y2="8.5"/></svg>"##,
        "icons/maximize.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linejoin="round"><rect x="3.5" y="3.5" width="9" height="9" rx="1"/></svg>"##,
        "icons/restore.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linejoin="round"><rect x="3" y="5" width="7.5" height="7.5" rx="1"/><path d="M5.5 5V3.5a1 1 0 0 1 1-1H12a1 1 0 0 1 1 1V9a1 1 0 0 1-1 1h-1.5"/></svg>"##,
        // Navigation
        "icons/chevron-left.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="10 3.5 5.5 8 10 12.5"/></svg>"##,
        "icons/chevron-right.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 3.5 10.5 8 6 12.5"/></svg>"##,
        "icons/chevron-up.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="3.5 10 8 5.5 12.5 10"/></svg>"##,
        "icons/chevron-down.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="3.5 6 8 10.5 12.5 6"/></svg>"##,
        "icons/arrow-up.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><line x1="8" y1="13" x2="8" y2="3.5"/><polyline points="4 7.5 8 3.5 12 7.5"/></svg>"##,
        "icons/refresh.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M13 8a5 5 0 1 1-1.35-3.42"/><polyline points="13 2.5 13 5.5 10 5.5"/></svg>"##,
        // Toolbar & file actions
        "icons/folder-plus.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2 4a1.5 1.5 0 0 1 1.5-1.5h2.6l1.3 1.5h5.1A1.5 1.5 0 0 1 14 5.5v6.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 12V4z"/><line x1="8" y1="6.8" x2="8" y2="10.8"/><line x1="6" y1="8.8" x2="10" y2="8.8"/></svg>"##,
        "icons/copy.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M3.5 10.5H3a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1h6.5a1 1 0 0 1 1 1v.5"/></svg>"##,
        "icons/scissors.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><circle cx="4.5" cy="4.5" r="2"/><circle cx="4.5" cy="11.5" r="2"/><line x1="13" y1="3.5" x2="6" y2="10.2"/><line x1="13" y1="12.5" x2="6" y2="5.8"/></svg>"##,
        "icons/clipboard.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="10" height="11" rx="1.5"/><path d="M6 3V2.2a.7.7 0 0 1 .7-.7h2.6a.7.7 0 0 1 .7.7V3"/></svg>"##,
        "icons/pencil.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M11.2 2.5a1.5 1.5 0 0 1 2.1 2.1L5.4 12.5 2.5 13.5l1-2.9 7.7-8.1z"/></svg>"##,
        "icons/trash.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="2.5 4.2 13.5 4.2"/><path d="M5.5 4.2V2.8a.8.8 0 0 1 .8-.8h3.4a.8.8 0 0 1 .8.8v1.4"/><path d="M4 4.2l.7 8.5a1.2 1.2 0 0 0 1.2 1.1h4.2a1.2 1.2 0 0 0 1.2-1.1l.7-8.5"/></svg>"##,
        "icons/search.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><circle cx="7" cy="7" r="4.5"/><line x1="10.4" y1="10.4" x2="13.8" y2="13.8"/></svg>"##,
        "icons/sort.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><line x1="3" y1="4.5" x2="13" y2="4.5"/><line x1="4.5" y1="8" x2="11.5" y2="8"/><line x1="6.5" y1="11.5" x2="9.5" y2="11.5"/></svg>"##,
        "icons/eye.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M1.8 8s2.3-4.2 6.2-4.2S14.2 8 14.2 8s-2.3 4.2-6.2 4.2S1.8 8 1.8 8z"/><circle cx="8" cy="8" r="1.8"/></svg>"##,
        "icons/external-link.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M10 2.5h3.5V6"/><line x1="7" y1="9" x2="13.5" y2="2.5"/><path d="M12.5 9.5v3a1 1 0 0 1-1 1h-8a1 1 0 0 1-1-1v-8a1 1 0 0 1 1-1h3"/></svg>"##,
        "icons/layout-grid.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linejoin="round"><rect x="2.2" y="2.2" width="4.6" height="4.6" rx="1"/><rect x="9.2" y="2.2" width="4.6" height="4.6" rx="1"/><rect x="2.2" y="9.2" width="4.6" height="4.6" rx="1"/><rect x="9.2" y="9.2" width="4.6" height="4.6" rx="1"/></svg>"##,
        "icons/list.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.5" stroke-linecap="round"><line x1="5" y1="4" x2="13.5" y2="4"/><line x1="5" y1="8" x2="13.5" y2="8"/><line x1="5" y1="12" x2="13.5" y2="12"/><circle cx="2.6" cy="4" r="0.8" fill="#000000" stroke="none"/><circle cx="2.6" cy="8" r="0.8" fill="#000000" stroke="none"/><circle cx="2.6" cy="12" r="0.8" fill="#000000" stroke="none"/></svg>"##,
        "icons/play.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#000000"><polygon points="5,3.2 13,8 5,12.8"/></svg>"##,
        "icons/check.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 8.5 6.5 12 13 4.5"/></svg>"##,
        "icons/calculator.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="1.8" width="10" height="12.4" rx="1.6"/><rect x="4.8" y="3.6" width="6.4" height="2.4" rx="0.5"/><line x1="5.2" y1="8.3" x2="6.2" y2="8.3"/><line x1="8" y1="8.3" x2="9" y2="8.3"/><line x1="10.8" y1="8.3" x2="10.8" y2="12"/><line x1="5.2" y1="10.3" x2="6.2" y2="10.3"/><line x1="8" y1="10.3" x2="9" y2="10.3"/><line x1="5.2" y1="12.2" x2="6.2" y2="12.2"/><line x1="8" y1="12.2" x2="9" y2="12.2"/></svg>"##,
        // States
        "icons/alert-triangle.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.2L1.8 13a.8.8 0 0 0 .7 1.2h11a.8.8 0 0 0 .7-1.2L8 2.2z"/><line x1="8" y1="6.2" x2="8" y2="9.4"/><circle cx="8" cy="11.6" r="0.6" fill="#000000"/></svg>"##,
        "icons/folder-open.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h2.6l1.3 1.5h4.1A1.5 1.5 0 0 1 13 6v1"/><path d="M2 12.5l1.4-5.2A1 1 0 0 1 4.4 6.5h9.4a.8.8 0 0 1 .8 1l-1.3 5a1.2 1.2 0 0 1-1.2.9H3.2A1.2 1.2 0 0 1 2 12.5z"/></svg>"##,
        "icons/search-x.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><circle cx="7" cy="7" r="4.5"/><line x1="10.4" y1="10.4" x2="13.8" y2="13.8"/><line x1="5.5" y1="5.5" x2="8.5" y2="8.5"/><line x1="8.5" y1="5.5" x2="5.5" y2="8.5"/></svg>"##,
        // Sidebar roots
        "icons/home.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2.2 7.2L8 2.4l5.8 4.8"/><path d="M3.6 6.2v6.6a1 1 0 0 0 1 1h2.2V9.8h2.4v4h2.2a1 1 0 0 0 1-1V6.2"/></svg>"##,
        "icons/user.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="5.2" r="2.6"/><path d="M3 13.4c.5-2.3 2.5-3.6 5-3.6s4.5 1.3 5 3.6"/></svg>"##,
        "icons/cloud.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M4.6 12.4h7.2a2.6 2.6 0 0 0 .4-5.1A3.6 3.6 0 0 0 5.3 6a2.8 2.8 0 0 0-.7 6.4z"/></svg>"##,
        "icons/desktop.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="1.8" y="2.5" width="12.4" height="8.5" rx="1.2"/><line x1="5.5" y1="13.5" x2="10.5" y2="13.5"/><line x1="8" y1="11" x2="8" y2="13.5"/></svg>"##,
        "icons/downloads.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><line x1="8" y1="2.5" x2="8" y2="10.5"/><polyline points="4.8 7.5 8 10.7 11.2 7.5"/><path d="M2.5 11.5v1.3a1 1 0 0 0 1 1h9a1 1 0 0 0 1-1v-1.3"/></svg>"##,
        "icons/download.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><line x1="8" y1="2.5" x2="8" y2="10.5"/><polyline points="4.8 7.5 8 10.7 11.2 7.5"/><path d="M2.5 11.5v1.3a1 1 0 0 0 1 1h9a1 1 0 0 0 1-1v-1.3"/></svg>"##,
        "icons/documents.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 2h6l3 3v8.5a1 1 0 0 1-1 1h-8a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1z"/><line x1="5.5" y1="7.5" x2="10.5" y2="7.5"/><line x1="5.5" y1="10.5" x2="9" y2="10.5"/></svg>"##,
        "icons/pictures.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2.5" width="12" height="11" rx="1.5"/><circle cx="5.5" cy="6" r="1.1"/><polyline points="3 12 6.5 8.5 9.2 11 11.2 9.2 13.5 12"/></svg>"##,
        "icons/music.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M6 12V4l7-1.5V10.5"/><circle cx="4.5" cy="12" r="1.6"/><circle cx="11.5" cy="10.5" r="1.6"/></svg>"##,
        "icons/videos.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="1.8" y="3.5" width="9" height="9" rx="1.3"/><polygon points="10.8 6.5 14.2 4.5 14.2 11.5 10.8 9.5"/></svg>"##,
        "icons/drive.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="4" width="12" height="8" rx="1.5"/><line x1="2" y1="9" x2="14" y2="9"/><circle cx="11.5" cy="10.6" r="0.6" fill="#000000"/></svg>"##,
        "icons/usb.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="4.2" y="5.6" width="7.6" height="8.2" rx="1.5"/><path d="M5.8 5.6V2.6a.6.6 0 0 1 .6-.6h3.2a.6.6 0 0 1 .6.6v3"/><line x1="7.1" y1="3.8" x2="7.1" y2="4.2"/><line x1="8.9" y1="3.8" x2="8.9" y2="4.2"/></svg>"##,
        "icons/device-phone.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="1.8" width="8" height="12.4" rx="1.6"/><line x1="7" y1="11.8" x2="9" y2="11.8"/></svg>"##,
        "icons/recycle-bin.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 4.2 13 4.2"/><path d="M6 4.2V2.8a.7.7 0 0 1 .7-.7h2.6a.7.7 0 0 1 .7.7v1.4"/><path d="M4.2 4.2l.6 8.6a1.1 1.1 0 0 0 1.1 1h4.2a1.1 1.1 0 0 0 1.1-1l.6-8.6"/><line x1="6.6" y1="6.8" x2="6.8" y2="11.2"/><line x1="9.4" y1="6.8" x2="9.2" y2="11.2"/></svg>"##,
        "icons/settings.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="2.2"/><path d="M6.9 2h2.2l.4 1.8 1.2.7 1.7-.4 1.1 1.9-1.2 1.2v1.6l1.2 1.2-1.1 1.9-1.7-.4-1.2.7-.4 1.8H6.9l-.4-1.8-1.2-.7-1.7.4-1.1-1.9 1.2-1.2V7.2L2.5 6l1.1-1.9 1.7.4 1.2-.7z"/></svg>"##,
        "icons/pin.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M9.8 2.4l3.8 3.8-1.4 1.4-1-.2-2.6 2.6.2 1.8-1.2 1.2-2.3-2.3-2.7 2.7-0.4-.4 2.7-2.7L2.6 8l1.2-1.2 1.8.2 2.6-2.6-.2-1z"/></svg>"##,
        "icons/star.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><path d="M8 1.8l1.9 3.9 4.3.6-3.1 3 .7 4.3L8 11.6l-3.8 2 .7-4.3-3.1-3 4.3-.6z"/></svg>"##,
        "icons/image-bg.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><rect x="1.8" y="2.6" width="12.4" height="9" rx="1.4"/><line x1="5.5" y1="13.8" x2="10.5" y2="13.8"/><line x1="8" y1="11.6" x2="8" y2="13.8"/><circle cx="5.2" cy="5.7" r="0.9"/><path d="M2.6 10.4l3-3 2.3 2.2 1.7-1.6 3.6 2.5"/></svg>"##,
        "icons/wrench.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><path d="M10.8 2.2a3.3 3.3 0 0 0-3.7 4.9L2.6 11.6a1.3 1.3 0 1 0 1.8 1.8l4.5-4.5a3.3 3.3 0 0 0 4.9-3.7l-1.8 1.8-1.8-.4-.4-1.8z"/></svg>"##,
        "icons/open-with.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2.5" width="12" height="11" rx="1.5"/><line x1="2" y1="5.5" x2="14" y2="5.5"/><path d="M6.2 9.6h4.2"/><polyline points="8.6 7.7 10.5 9.6 8.6 11.5"/></svg>"##,
        "icons/file-plus.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 2h5.8l3.2 3.2v8.3a1 1 0 0 1-1 1h-8a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1z"/><polyline points="9.3 2 9.3 5.2 12.5 5.2"/><line x1="8" y1="7.6" x2="8" y2="11.6"/><line x1="6" y1="9.6" x2="10" y2="9.6"/></svg>"##,
        "icons/terminal.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="1.8" y="2.5" width="12.4" height="11" rx="2"/><polyline points="4.6 6.2 7 8.2 4.6 10.2"/><line x1="8.2" y1="10.2" x2="11.4" y2="10.2"/></svg>"##,
        "icons/layers.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><polygon points="8 2 14 5.2 8 8.4 2 5.2"/><polyline points="2 8.2 8 11.4 14 8.2"/><polyline points="2 11.2 8 14.4 14 11.2"/></svg>"##,
        "icons/archive-extract.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 5.8h11v6.9a1.2 1.2 0 0 1-1.2 1.2H3.7a1.2 1.2 0 0 1-1.2-1.2V5.8z"/><line x1="8" y1="8.2" x2="8" y2="2.2"/><polyline points="5.5 4.6 8 2.1 10.5 4.6"/></svg>"##,
        "icons/hash.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><line x1="3" y1="5.8" x2="13" y2="5.8"/><line x1="2.5" y1="10.2" x2="12.5" y2="10.2"/><line x1="6.4" y1="2.5" x2="4.8" y2="13.5"/><line x1="11.2" y1="2.5" x2="9.6" y2="13.5"/></svg>"##,
        "icons/more-horizontal.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><circle cx="3.5" cy="8" r="0.8" fill="#000000"/><circle cx="8" cy="8" r="0.8" fill="#000000"/><circle cx="12.5" cy="8" r="0.8" fill="#000000"/></svg>"##,
        "icons/undo.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="5.5 3 2.5 6 5.5 9"/><path d="M2.5 6h6.5a3.5 3.5 0 0 1 0 7H6.5"/></svg>"##,
        // Entry categories
        "icons/cat-folder.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="#000000" fill-opacity="0.22" stroke="#000000" stroke-width="1.3" stroke-linejoin="round"><path d="M1.8 4A1.5 1.5 0 0 1 3.3 2.5h2.8l1.3 1.5h5.3A1.5 1.5 0 0 1 14.2 5.5v6.5a1.5 1.5 0 0 1-1.5 1.5H3.3A1.5 1.5 0 0 1 1.8 12V4z"/></svg>"##,
        "icons/cat-code.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="5.5 4.5 2.2 8 5.5 11.5"/><polyline points="10.5 4.5 13.8 8 10.5 11.5"/><line x1="9" y1="3.5" x2="7" y2="12.5"/></svg>"##,
        "icons/cat-config.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="2.2"/><path d="M8 2.2v1.4M8 12.4v1.4M2.2 8h1.4M12.4 8h1.4M3.9 3.9l1 1M11.1 11.1l1 1M12.1 3.9l-1 1M4.9 11.1l-1 1"/></svg>"##,
        "icons/cat-document.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 2h6l3 3v8.5a1 1 0 0 1-1 1h-8a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1z"/><line x1="5.2" y1="7.2" x2="10.8" y2="7.2"/><line x1="5.2" y1="9.8" x2="10.8" y2="9.8"/><line x1="5.2" y1="12.2" x2="8.5" y2="12.2"/></svg>"##,
        "icons/cat-image.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2.5" width="12" height="11" rx="1.5"/><circle cx="5.5" cy="6" r="1.1"/><polyline points="3 12 6.5 8.5 9.2 11 11.2 9.2 13.5 12"/></svg>"##,
        "icons/cat-video.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="12" height="10" rx="1.5"/><polygon points="6.5 5.6 10.6 8 6.5 10.4"/></svg>"##,
        "icons/cat-audio.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M6 12V4l7-1.5V10.5"/><circle cx="4.5" cy="12" r="1.6"/><circle cx="11.5" cy="10.5" r="1.6"/></svg>"##,
        "icons/cat-archive.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="2.5" width="11" height="3" rx="0.8"/><path d="M3.5 5.5v7.2a1 1 0 0 0 1 1h7a1 1 0 0 0 1-1V5.5"/><line x1="6.5" y1="8.5" x2="9.5" y2="8.5"/></svg>"##,
        "icons/cat-executable.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2.5" width="12" height="11" rx="1.5"/><polyline points="4.8 6.5 7 8.5 4.8 10.5"/><line x1="8.2" y1="10.5" x2="11.2" y2="10.5"/></svg>"##,
        "icons/cat-default.svg" => br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 2h6l3 3v8.5a1 1 0 0 1-1 1h-8a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1z"/><polyline points="9.5 2 9.5 5 12.5 5"/></svg>"##,
        _ => return None,
    };
    Some(s)
}
