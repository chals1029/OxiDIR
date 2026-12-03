use std::path::{Path, PathBuf};

use oxidir::fs::{SortColumn, SortOrder};
use serde::{Deserialize, Serialize};

pub const ZOOM_MIN: u16 = 75;
pub const ZOOM_MAX: u16 = 200;
pub const ZOOM_DEFAULT: u16 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AppTheme {
    #[default]
    #[serde(alias = "LiquidGlass", alias = "SmokedObsidian")]
    ObsidianGlass,
    MidnightSlate,
    PureBlack,
    FrostedLight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum IconStyle {
    #[default]
    Colorful,
    Monochrome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AppFont {
    #[default]
    SegoeUi,
    Bahnschrift,
    CascadiaMono,
    Georgia,
}

impl AppFont {
    pub fn family(self) -> &'static str {
        match self {
            Self::SegoeUi => "Segoe UI",
            Self::Bahnschrift => "Bahnschrift",
            Self::CascadiaMono => "Cascadia Mono",
            Self::Georgia => "Georgia",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ViewMode {
    #[default]
    List,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConfigSortColumn {
    #[default]
    Name,
    Modified,
    Type,
    Size,
}

impl From<SortColumn> for ConfigSortColumn {
    fn from(value: SortColumn) -> Self {
        match value {
            SortColumn::Name => Self::Name,
            SortColumn::Modified => Self::Modified,
            SortColumn::Type => Self::Type,
            SortColumn::Size => Self::Size,
        }
    }
}

impl From<ConfigSortColumn> for SortColumn {
    fn from(value: ConfigSortColumn) -> Self {
        match value {
            ConfigSortColumn::Name => Self::Name,
            ConfigSortColumn::Modified => Self::Modified,
            ConfigSortColumn::Type => Self::Type,
            ConfigSortColumn::Size => Self::Size,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConfigSortOrder {
    #[default]
    Asc,
    Desc,
}

impl From<SortOrder> for ConfigSortOrder {
    fn from(value: SortOrder) -> Self {
        match value {
            SortOrder::Asc => Self::Asc,
            SortOrder::Desc => Self::Desc,
        }
    }
}

impl From<ConfigSortOrder> for SortOrder {
    fn from(value: ConfigSortOrder) -> Self {
        match value {
            ConfigSortOrder::Asc => Self::Asc,
            ConfigSortOrder::Desc => Self::Desc,
        }
    }
}

fn default_zoom_percent() -> u16 {
    ZOOM_DEFAULT
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub show_hidden: bool,
    pub preview_open: bool,
    pub sidebar_open: bool,
    pub sort_col: ConfigSortColumn,
    pub sort_order: ConfigSortOrder,
    pub last_path: Option<PathBuf>,
    #[serde(default = "default_zoom_percent")]
    pub zoom_percent: u16,
    #[serde(default)]
    pub view_mode: ViewMode,
    #[serde(default = "default_true")]
    pub show_list_thumbnails: bool,
    #[serde(default)]
    pub pinned_items: Vec<PathBuf>,
    #[serde(default)]
    pub theme: AppTheme,
    #[serde(default)]
    pub icon_style: IconStyle,
    #[serde(default)]
    pub font: AppFont,
    #[serde(default)]
    pub split_open: bool,
    #[serde(default = "default_true")]
    pub check_updates_on_startup: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            show_hidden: false,
            preview_open: true,
            sidebar_open: true,
            sort_col: ConfigSortColumn::Name,
            sort_order: ConfigSortOrder::Asc,
            last_path: None,
            zoom_percent: ZOOM_DEFAULT,
            view_mode: ViewMode::List,
            show_list_thumbnails: true,
            pinned_items: Vec::new(),
            theme: AppTheme::ObsidianGlass,
            icon_style: IconStyle::Colorful,
            font: AppFont::SegoeUi,
            split_open: false,
            check_updates_on_startup: true,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|dir| dir.join("OxiDIR").join("config.json"))
    }

    pub fn legacy_config_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|dir| dir.join("ChalzFiles").join("config.json"))
    }

    pub fn load() -> Self {
        Self::load_with_paths(
            Self::config_path().as_deref(),
            Self::legacy_config_path().as_deref(),
        )
    }

    fn load_with_paths(primary: Option<&Path>, legacy: Option<&Path>) -> Self {
        let mut cfg = if let Some(path) = primary.filter(|p| p.exists()) {
            Self::load_from(path)
        } else if let Some(path) = legacy.filter(|p| p.exists()) {
            Self::load_from(path)
        } else {
            Self::default()
        };
        cfg.zoom_percent = cfg.zoom_percent.clamp(ZOOM_MIN, ZOOM_MAX);
        cfg
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&raw).unwrap_or_default();
        cfg.zoom_percent = cfg.zoom_percent.clamp(ZOOM_MIN, ZOOM_MAX);
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = Self::config_path() else {
            return Ok(());
        };
        self.save_to(&path)
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json.as_bytes())?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn resolve_start_path(&self) -> PathBuf {
        if let Some(path) = self.last_path.as_ref().filter(|p| p.is_dir()) {
            return path.clone();
        }
        if let Some(home) = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
        {
            return home;
        }
        PathBuf::from(r"C:\")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_atomic() {
        let dir = std::env::temp_dir().join(format!("oxidir-cfg-{}", std::process::id()));
        let path = dir.join("config.json");
        for (theme, icon_style, font, split_open, check_updates) in [
            (AppTheme::ObsidianGlass, IconStyle::Colorful, AppFont::SegoeUi, false, true),
            (AppTheme::MidnightSlate, IconStyle::Monochrome, AppFont::Bahnschrift, true, false),
            (AppTheme::PureBlack, IconStyle::Colorful, AppFont::CascadiaMono, true, true),
            (AppTheme::FrostedLight, IconStyle::Monochrome, AppFont::Georgia, false, false),
        ] {
            let cfg = AppConfig {
                show_hidden: true,
                preview_open: false,
                sidebar_open: true,
                sort_col: ConfigSortColumn::Size,
                sort_order: ConfigSortOrder::Desc,
                last_path: Some(PathBuf::from(r"C:\Windows")),
                zoom_percent: 160,
                view_mode: ViewMode::Grid,
                show_list_thumbnails: false,
                pinned_items: vec![PathBuf::from(r"C:\Windows\notepad.exe")],
                theme,
                icon_style,
                font,
                split_open,
                check_updates_on_startup: check_updates,
            };
            cfg.save_to(&path).expect("save config");
            let loaded = AppConfig::load_from(&path);
            assert_eq!(cfg, loaded);
            assert_eq!(loaded.theme, theme);
            assert_eq!(loaded.icon_style, icon_style);
            assert_eq!(loaded.font, font);
            assert_eq!(loaded.split_open, split_open);
            assert_eq!(loaded.check_updates_on_startup, check_updates);
            assert_eq!(loaded.zoom_percent, 160);
            assert_eq!(loaded.view_mode, ViewMode::Grid);
            assert!(!loaded.show_list_thumbnails);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_defaults_and_clamps_zoom() {
        let loaded = AppConfig::load_from(Path::new(r"Z:\definitely_missing_oxidir_cfg\config.json"));
        assert_eq!(loaded, AppConfig::default());
        assert_eq!(loaded.zoom_percent, 100);
        assert_eq!(loaded.view_mode, ViewMode::List);
        assert!(loaded.show_list_thumbnails);
        assert_eq!(loaded.theme, AppTheme::ObsidianGlass);
        assert_eq!(loaded.icon_style, IconStyle::Colorful);
        assert_eq!(loaded.font, AppFont::SegoeUi);
        assert!(!loaded.split_open);
        assert!(loaded.check_updates_on_startup);

        let dir = std::env::temp_dir().join(format!("oxidir-cfg-legacy-{}", std::process::id()));
        let path = dir.join("config.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, r#"{"theme":"LiquidGlass","zoom_percent":250}"#).unwrap();
        let legacy = AppConfig::load_from(&path);
        assert_eq!(legacy.theme, AppTheme::ObsidianGlass);
        assert_eq!(legacy.icon_style, IconStyle::Colorful);
        assert_eq!(legacy.font, AppFont::SegoeUi);
        assert!(!legacy.split_open);
        assert!(legacy.check_updates_on_startup);
        assert_eq!(legacy.zoom_percent, ZOOM_MAX);
        assert_eq!(legacy.view_mode, ViewMode::List);
        assert!(legacy.show_list_thumbnails);

        std::fs::write(&path, r#"{"theme":"SmokedObsidian"}"#).unwrap();
        let smoked = AppConfig::load_from(&path);
        assert_eq!(smoked.theme, AppTheme::ObsidianGlass);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_migrates_from_legacy_chalzfiles_when_oxidir_missing() {
        let dir = std::env::temp_dir().join(format!("oxidir-cfg-migrate-{}", std::process::id()));
        let primary = dir.join("OxiDIR").join("config.json");
        let legacy = dir.join("ChalzFiles").join("config.json");

        let legacy_cfg = AppConfig {
            theme: AppTheme::MidnightSlate,
            font: AppFont::CascadiaMono,
            zoom_percent: 125,
            pinned_items: vec![PathBuf::from(r"C:\Windows")],
            ..AppConfig::default()
        };
        legacy_cfg.save_to(&legacy).expect("save legacy config");

        let migrated = AppConfig::load_with_paths(Some(&primary), Some(&legacy));
        assert_eq!(migrated.theme, AppTheme::MidnightSlate);
        assert_eq!(migrated.font, AppFont::CascadiaMono);
        assert_eq!(migrated.zoom_percent, 125);
        assert_eq!(migrated.pinned_items, vec![PathBuf::from(r"C:\Windows")]);

        let primary_cfg = AppConfig {
            theme: AppTheme::FrostedLight,
            zoom_percent: 150,
            ..AppConfig::default()
        };
        primary_cfg.save_to(&primary).expect("save primary config");

        let preferred = AppConfig::load_with_paths(Some(&primary), Some(&legacy));
        assert_eq!(preferred.theme, AppTheme::FrostedLight);
        assert_eq!(preferred.zoom_percent, 150);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
