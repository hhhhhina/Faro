use std::collections::BTreeMap;

use chrono::Utc;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;

use crate::db::FaroDb;
use crate::error::{FaroError, Result};

pub const THEME_CONFIG_META_KEY: &str = "theme_config";
pub const LOCAL_APPEARANCE_META_KEY: &str = "local_appearance_config";
pub const MIN_FONT_SCALE: f64 = 0.85;
pub const MAX_FONT_SCALE: f64 = 1.35;
pub const MIN_BLUR_PX: f64 = 0.0;
pub const MAX_BLUR_PX: f64 = 100.0;
pub const MIN_OPACITY: f64 = 0.0;
pub const MAX_OPACITY: f64 = 1.0;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerRadius {
    Sharp,
    #[default]
    Standard,
    Rounded,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlassStyle {
    #[default]
    Liquid,
    Frosted,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmbientMode {
    #[default]
    Silk,
    #[serde(alias = "glow")]
    Aurora,
    Dots,
    Minimal,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidebarMode {
    #[default]
    Expanded,
    Collapsed,
    Capsule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HomeLayout {
    #[default]
    Cockpit,
    Bubbles,
}

const MAX_HOME_BUBBLE_ORDER_ENTRIES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisibleModules {
    pub today: bool,
    pub next_7_days: bool,
    pub calendar: bool,
    pub eisenhower: bool,
    pub habits: bool,
    pub pomodoro: bool,
}

impl Default for VisibleModules {
    fn default() -> Self {
        Self {
            today: true,
            next_7_days: true,
            calendar: true,
            eisenhower: true,
            habits: true,
            pomodoro: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemePreset {
    pub id: String,
    pub name: String,
    pub color_mode: ColorMode,
    pub accent_color: String,
    pub surface_bg: String,
    pub card_bg: String,
    pub text_primary: String,
    pub text_secondary: String,
    pub corner_radius: CornerRadius,
    pub density: Density,
}

impl ThemePreset {
    pub fn to_theme_config(&self) -> ThemeConfig {
        ThemeConfig {
            preset_id: self.id.clone(),
            color_mode: self.color_mode,
            accent_color: self.accent_color.clone(),
            corner_radius: self.corner_radius,
            font_scale: 1.0,
            density: self.density,
            visible_modules: VisibleModules::default(),
            glass_style: GlassStyle::Liquid,
            ambient_mode: AmbientMode::Silk,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub preset_id: String,
    pub color_mode: ColorMode,
    pub accent_color: String,
    pub corner_radius: CornerRadius,
    pub font_scale: f64,
    pub density: Density,
    pub visible_modules: VisibleModules,
    pub glass_style: GlassStyle,
    pub ambient_mode: AmbientMode,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            preset_id: "mist-light".to_string(),
            color_mode: ColorMode::System,
            accent_color: "#3b82f6".to_string(),
            corner_radius: CornerRadius::Standard,
            font_scale: 1.0,
            density: Density::Comfortable,
            visible_modules: VisibleModules::default(),
            glass_style: GlassStyle::Liquid,
            ambient_mode: AmbientMode::Silk,
        }
    }
}

impl ThemeConfig {
    pub fn presets() -> Vec<ThemePreset> {
        vec![
            ThemePreset {
                id: "mist-light".to_string(),
                name: "晨雾白".to_string(),
                color_mode: ColorMode::Light,
                accent_color: "#3b82f6".to_string(),
                surface_bg: "#f6f8fb".to_string(),
                card_bg: "rgba(255, 255, 255, 0.78)".to_string(),
                text_primary: "#0f172a".to_string(),
                text_secondary: "#475569".to_string(),
                corner_radius: CornerRadius::Standard,
                density: Density::Comfortable,
            },
            ThemePreset {
                id: "obsidian-dark".to_string(),
                name: "黑曜玻璃".to_string(),
                color_mode: ColorMode::Dark,
                accent_color: "#6366f1".to_string(),
                surface_bg: "#0b0f17".to_string(),
                card_bg: "rgba(20, 26, 38, 0.76)".to_string(),
                text_primary: "#f8fafc".to_string(),
                text_secondary: "#94a3b8".to_string(),
                corner_radius: CornerRadius::Standard,
                density: Density::Comfortable,
            },
            ThemePreset {
                id: "sky-gray".to_string(),
                name: "晴空浅灰".to_string(),
                color_mode: ColorMode::Light,
                accent_color: "#0ea5e9".to_string(),
                surface_bg: "#eef2f6".to_string(),
                card_bg: "rgba(255, 255, 255, 0.72)".to_string(),
                text_primary: "#1e293b".to_string(),
                text_secondary: "#64748b".to_string(),
                corner_radius: CornerRadius::Standard,
                density: Density::Comfortable,
            },
            ThemePreset {
                id: "warm-paper".to_string(),
                name: "暖纸护眼".to_string(),
                color_mode: ColorMode::Light,
                accent_color: "#d97706".to_string(),
                surface_bg: "#f7f3e9".to_string(),
                card_bg: "rgba(255, 252, 245, 0.82)".to_string(),
                text_primary: "#292524".to_string(),
                text_secondary: "#57534e".to_string(),
                corner_radius: CornerRadius::Standard,
                density: Density::Comfortable,
            },
            ThemePreset {
                id: "sage-glass".to_string(),
                name: "森绿通透".to_string(),
                color_mode: ColorMode::Light,
                accent_color: "#10b981".to_string(),
                surface_bg: "#eef6f2".to_string(),
                card_bg: "rgba(255, 255, 255, 0.74)".to_string(),
                text_primary: "#142922".to_string(),
                text_secondary: "#4d6b5f".to_string(),
                corner_radius: CornerRadius::Standard,
                density: Density::Comfortable,
            },
        ]
    }

    pub fn from_preset(preset_id: &str) -> Result<ThemeConfig> {
        Self::presets()
            .into_iter()
            .find(|preset| preset.id == preset_id)
            .map(|preset| preset.to_theme_config())
            .ok_or_else(|| FaroError::Validation(format!("unknown theme preset: {preset_id}")))
    }

    pub fn normalized(&self) -> Result<ThemeConfig> {
        let preset_id = self.preset_id.trim();
        if preset_id.is_empty() {
            return Err(FaroError::Validation(
                "theme preset_id cannot be empty".into(),
            ));
        }
        let accent_color = validate_hex_color(&self.accent_color)?;
        let font_scale =
            validate_finite_and_clamp(self.font_scale, MIN_FONT_SCALE, MAX_FONT_SCALE, "font_scale")?;
        Ok(ThemeConfig {
            preset_id: preset_id.to_string(),
            color_mode: self.color_mode,
            accent_color,
            corner_radius: self.corner_radius,
            font_scale,
            density: self.density,
            visible_modules: self.visible_modules.clone(),
            glass_style: self.glass_style,
            ambient_mode: self.ambient_mode,
        })
    }

    pub fn export_json(&self) -> String {
        let sanitized = ThemeConfig {
            preset_id: self.preset_id.clone(),
            color_mode: self.color_mode,
            accent_color: self.accent_color.clone(),
            corner_radius: self.corner_radius,
            font_scale: if self.font_scale.is_finite() {
                self.font_scale.clamp(MIN_FONT_SCALE, MAX_FONT_SCALE)
            } else {
                1.0
            },
            density: self.density,
            visible_modules: self.visible_modules.clone(),
            glass_style: self.glass_style,
            ambient_mode: self.ambient_mode,
        };
        serde_json::to_string_pretty(&sanitized).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn import_json(raw: &str) -> Result<ThemeConfig> {
        let parsed: ThemeConfig = serde_json::from_str(raw)
            .map_err(|err| FaroError::Validation(format!("invalid theme JSON: {err}")))?;
        parsed.normalized()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetStyle {
    pub opacity: f64,
    pub blur_px: f64,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub locked: bool,
}

impl Default for WidgetStyle {
    fn default() -> Self {
        Self {
            opacity: 0.88,
            blur_px: 18.0,
            x: None,
            y: None,
            width: None,
            height: None,
            locked: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalAppearanceConfig {
    pub background_image_path: Option<String>,
    pub background_blur_px: f64,
    pub background_dim_opacity: f64,
    pub window_opacity: f64,
    pub widget_styles: BTreeMap<String, WidgetStyle>,
    pub sidebar_mode: SidebarMode,
    #[serde(default)]
    pub home_layout: HomeLayout,
    #[serde(default)]
    pub home_bubble_order: Vec<String>,
}

impl Default for LocalAppearanceConfig {
    fn default() -> Self {
        Self {
            background_image_path: None,
            background_blur_px: 16.0,
            background_dim_opacity: 0.0,
            window_opacity: 0.78,
            widget_styles: BTreeMap::new(),
            sidebar_mode: SidebarMode::Expanded,
            home_layout: HomeLayout::Cockpit,
            home_bubble_order: Vec::new(),
        }
    }
}

const ALLOWED_DATA_IMAGE_PREFIXES: &[&str] = &[
    "data:image/png;",
    "data:image/jpeg;",
    "data:image/jpg;",
    "data:image/webp;",
    "data:image/gif;",
    "data:image/avif;",
    "data:image/bmp;",
    "data:image/x-icon;",
];

pub fn validate_background_image_path(raw: &str) -> Result<String> {
    if raw.chars().any(char::is_control) {
        return Err(FaroError::Validation(
            "background_image_path cannot contain control characters".into(),
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("javascript:") || lower.starts_with("vbscript:") {
        return Err(FaroError::Validation(
            "background_image_path must be a local path or safe image data URI (remote URLs are disallowed)".into(),
        ));
    }
    if lower.starts_with("data:") {
        if !ALLOWED_DATA_IMAGE_PREFIXES
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        {
            return Err(FaroError::Validation(
                "background_image_path data URI must use a safe raster image MIME type".into(),
            ));
        }
        return Ok(trimmed.to_string());
    }
    if lower.starts_with("asset://localhost/") {
        if crate::settings::SettingsRepo::path_contains_parent_dir(trimmed) {
            return Err(FaroError::Validation(
                "background_image_path cannot contain parent-directory traversal ('..')".into(),
            ));
        }
        return Ok(trimmed.to_string());
    }
    let validated = crate::settings::SettingsRepo::validate_local_import_path(trimmed)?;
    if let Some(colon_idx) = lower.find(':') {
        if colon_idx > 1 {
            return Err(FaroError::Validation(
                "background_image_path uses an unsupported URI scheme".into(),
            ));
        }
    }
    Ok(validated.to_string())
}

impl LocalAppearanceConfig {
    pub fn normalized(&self) -> Result<LocalAppearanceConfig> {
        let background_image_path = match self.background_image_path.as_deref() {
            Some(raw) => {
                let validated = validate_background_image_path(raw)?;
                if validated.is_empty() {
                    None
                } else {
                    Some(validated)
                }
            }
            None => None,
        };
        let background_blur_px = validate_finite_and_clamp(
            self.background_blur_px,
            MIN_BLUR_PX,
            MAX_BLUR_PX,
            "background_blur_px",
        )?;
        let background_dim_opacity = validate_finite_and_clamp(
            self.background_dim_opacity,
            MIN_OPACITY,
            MAX_OPACITY,
            "background_dim_opacity",
        )?;
        let window_opacity = validate_finite_and_clamp(
            self.window_opacity,
            MIN_OPACITY,
            MAX_OPACITY,
            "window_opacity",
        )?;

        let mut widget_styles = BTreeMap::new();
        for (widget_id, style) in &self.widget_styles {
            let trimmed_id = widget_id.trim();
            if trimmed_id.is_empty() {
                return Err(FaroError::Validation(
                    "widget_styles key cannot be empty".into(),
                ));
            }
            let opacity = validate_finite_and_clamp(
                style.opacity,
                MIN_OPACITY,
                MAX_OPACITY,
                "widget_styles.opacity",
            )?;
            let blur_px = validate_finite_and_clamp(
                style.blur_px,
                MIN_BLUR_PX,
                MAX_BLUR_PX,
                "widget_styles.blur_px",
            )?;
            widget_styles.insert(
                trimmed_id.to_string(),
                WidgetStyle {
                    opacity,
                    blur_px,
                    x: style.x,
                    y: style.y,
                    width: style.width,
                    height: style.height,
                    locked: style.locked,
                },
            );
        }

        let mut seen_bubbles = std::collections::HashSet::new();
        let mut home_bubble_order = Vec::new();
        for item in &self.home_bubble_order {
            let trimmed = item.trim();
            if trimmed.is_empty() {
                continue;
            }
            if seen_bubbles.insert(trimmed.to_string()) {
                home_bubble_order.push(trimmed.to_string());
                if home_bubble_order.len() >= MAX_HOME_BUBBLE_ORDER_ENTRIES {
                    break;
                }
            }
        }

        Ok(LocalAppearanceConfig {
            background_image_path,
            background_blur_px,
            background_dim_opacity,
            window_opacity,
            widget_styles,
            sidebar_mode: self.sidebar_mode,
            home_layout: self.home_layout,
            home_bubble_order,
        })
    }
}

pub struct ThemeRepo;

impl ThemeRepo {
    pub fn load_theme(db: &FaroDb) -> Result<ThemeConfig> {
        match read_meta_json::<ThemeConfig>(db, THEME_CONFIG_META_KEY)? {
            Some(config) => config.normalized(),
            None => Ok(ThemeConfig::default()),
        }
    }

    pub fn save_theme(db: &FaroDb, config: &ThemeConfig) -> Result<ThemeConfig> {
        let normalized = config.normalized()?;
        let now = Utc::now().timestamp_millis();

        db.with_immediate_tx(|tx| {
            let hlc = db.next_hlc();
            Self::save_theme_in_tx(tx, db.device_id(), hlc, &normalized, now)
        })
    }

    pub(crate) fn save_theme_in_tx(
        tx: &Transaction<'_>,
        device_id: &str,
        hlc: i64,
        config: &ThemeConfig,
        now: i64,
    ) -> Result<ThemeConfig> {
        let normalized = config.normalized()?;
        let serialized = serde_json::to_string(&normalized)
            .map_err(|err| FaroError::Validation(format!("failed to serialize theme: {err}")))?;
        upsert_meta(tx, THEME_CONFIG_META_KEY, &serialized, now)?;
        let patch = json!({
            "key": THEME_CONFIG_META_KEY,
            "value": serialized,
            "updated_at": now,
            "deleted_at": serde_json::Value::Null,
        })
        .to_string();
        FaroDb::record_sync_op(
            tx,
            device_id,
            hlc,
            "app_meta",
            THEME_CONFIG_META_KEY,
            &patch,
        )?;
        Ok(normalized)
    }

    pub fn load_local_appearance(db: &FaroDb) -> Result<LocalAppearanceConfig> {
        match read_meta_json::<LocalAppearanceConfig>(db, LOCAL_APPEARANCE_META_KEY)? {
            Some(mut config) => {
                if let Some(raw) = config.background_image_path.as_deref() {
                    if !raw.trim().is_empty() && validate_background_image_path(raw).is_err() {
                        config.background_image_path = None;
                    }
                }
                config.normalized()
            }
            None => Ok(LocalAppearanceConfig::default()),
        }
    }

    pub fn save_local_appearance(
        db: &FaroDb,
        config: &LocalAppearanceConfig,
    ) -> Result<LocalAppearanceConfig> {
        let normalized = config.normalized()?;
        let now = Utc::now().timestamp_millis();

        db.with_immediate_tx(|tx| {
            // Device-local appearance must never emit sync_ops or allocate HLCs.
            Self::save_local_appearance_in_tx(tx, &normalized, now)
        })
    }

    pub(crate) fn save_local_appearance_in_tx(
        tx: &Transaction<'_>,
        config: &LocalAppearanceConfig,
        now: i64,
    ) -> Result<LocalAppearanceConfig> {
        let normalized = config.normalized()?;
        let serialized = serde_json::to_string(&normalized).map_err(|err| {
            FaroError::Validation(format!("failed to serialize local appearance: {err}"))
        })?;
        // Device-local appearance must never emit sync_ops or allocate HLCs.
        upsert_meta(tx, LOCAL_APPEARANCE_META_KEY, &serialized, now)?;
        Ok(normalized)
    }
}

fn validate_hex_color(color: &str) -> Result<String> {
    if color.len() == 7
        && color.starts_with('#')
        && color[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        Ok(color.to_string())
    } else {
        Err(FaroError::Validation(format!(
            "invalid hex accent color '{color}', expected #RRGGBB"
        )))
    }
}

pub(crate) fn validate_finite_and_clamp(value: f64, min: f64, max: f64, field: &str) -> Result<f64> {
    if !value.is_finite() {
        return Err(FaroError::Validation(format!("{field} must be finite")));
    }
    Ok(value.clamp(min, max))
}

pub(crate) fn read_meta_json<T: DeserializeOwned>(db: &FaroDb, key: &str) -> Result<Option<T>> {
    let raw: Option<String> = db
        .conn()
        .query_row(
            "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
            [key],
            |row| row.get(0),
        )
        .optional()?;
    raw.map(|json_str| {
        serde_json::from_str::<T>(&json_str)
            .map_err(|err| FaroError::Validation(format!("corrupt {key} metadata: {err}")))
    })
    .transpose()
}

pub(crate) fn upsert_meta(tx: &Transaction<'_>, key: &str, value: &str, now: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
         VALUES (?1, ?2, ?3, ?3, NULL)
         ON CONFLICT(key) DO UPDATE SET
             value = excluded.value,
             updated_at = excluded.updated_at,
             deleted_at = NULL",
        params![key, value, now],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::FaroError;

    #[test]
    fn presets_match_spec_ids_and_chinese_labels() {
        let presets = ThemeConfig::presets();
        let pairs: Vec<(&str, &str)> = presets
            .iter()
            .map(|p| (p.id.as_str(), p.name.as_str()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("mist-light", "晨雾白"),
                ("obsidian-dark", "黑曜玻璃"),
                ("sky-gray", "晴空浅灰"),
                ("warm-paper", "暖纸护眼"),
                ("sage-glass", "森绿通透"),
            ]
        );

        for preset in &presets {
            let cfg = preset.to_theme_config();
            assert_eq!(cfg.preset_id, preset.id);
            let roundtrip = ThemeConfig::import_json(&cfg.export_json()).unwrap();
            assert_eq!(roundtrip, cfg);
        }

        assert!(ThemeConfig::from_preset("obsidian-dark").is_ok());
        assert!(matches!(
            ThemeConfig::from_preset("unknown-preset"),
            Err(FaroError::Validation(_))
        ));
    }

    #[test]
    fn export_json_omits_local_appearance_and_round_trips() {
        let db = FaroDb::open_in_memory().unwrap();
        let mut widget_styles = BTreeMap::new();
        widget_styles.insert(
            "today".to_string(),
            WidgetStyle {
                opacity: 0.75,
                blur_px: 20.0,
                x: Some(120),
                y: Some(80),
                width: Some(360),
                height: Some(520),
                locked: true,
            },
        );
        let local = LocalAppearanceConfig {
            background_image_path: Some(r"C:\Users\demo\Pictures\wallpaper.png".to_string()),
            background_blur_px: 24.0,
            background_dim_opacity: 0.35,
            window_opacity: 0.85,
            widget_styles,
            sidebar_mode: SidebarMode::Capsule,
            ..LocalAppearanceConfig::default()
        };
        ThemeRepo::save_local_appearance(&db, &local).unwrap();

        let theme = ThemeConfig {
            preset_id: "obsidian-dark".to_string(),
            color_mode: ColorMode::Dark,
            accent_color: "#6366f1".to_string(),
            corner_radius: CornerRadius::Rounded,
            font_scale: 1.15,
            density: Density::Compact,
            visible_modules: VisibleModules {
                eisenhower: false,
                habits: false,
                ..VisibleModules::default()
            },
            glass_style: GlassStyle::Liquid,
            ambient_mode: AmbientMode::Silk,
        };
        ThemeRepo::save_theme(&db, &theme).unwrap();

        let exported = ThemeRepo::load_theme(&db).unwrap().export_json();
        for forbidden in [
            "background_image_path",
            "wallpaper.png",
            "background_blur_px",
            "background_dim_opacity",
            "window_opacity",
            "widget_styles",
        ] {
            assert!(
                !exported.contains(forbidden),
                "theme.json must never contain local field {forbidden}: {exported}"
            );
        }

        let imported = ThemeConfig::import_json(&exported).unwrap();
        assert_eq!(imported, theme);
    }

    #[test]
    fn import_json_validates_hex_color_and_clamps_font_scale() {
        assert!(matches!(
            ThemeConfig::import_json("{not valid json"),
            Err(FaroError::Validation(_))
        ));

        for bad_color in ["red", "#fff", "6366f1", "#12345g", "#12345678", "", " #6366f1"] {
            let raw = format!(r#"{{"accent_color": "{bad_color}"}}"#);
            assert!(
                matches!(ThemeConfig::import_json(&raw), Err(FaroError::Validation(_))),
                "expected Validation error for color {bad_color:?}"
            );
        }

        assert!(matches!(
            ThemeConfig::import_json(r#"{"preset_id": "   "}"#),
            Err(FaroError::Validation(_))
        ));

        let low = ThemeConfig::import_json(r##"{"accent_color":"#00AAff","font_scale":0.4}"##).unwrap();
        assert_eq!(low.accent_color, "#00AAff");
        assert!((low.font_scale - MIN_FONT_SCALE).abs() < f64::EPSILON);

        let high = ThemeConfig::import_json(r##"{"accent_color":"#6366f1","font_scale":2.5}"##).unwrap();
        assert!((high.font_scale - MAX_FONT_SCALE).abs() < f64::EPSILON);
    }

    #[test]
    fn theme_repo_persists_theme_with_sync_op_and_defaults_when_empty() {
        let db = FaroDb::open_in_memory().unwrap();
        assert_eq!(ThemeRepo::load_theme(&db).unwrap(), ThemeConfig::default());

        let initial_hlc = db.current_hlc();
        let invalid = ThemeConfig {
            accent_color: "invalid".to_string(),
            ..ThemeConfig::default()
        };
        assert!(matches!(
            ThemeRepo::save_theme(&db, &invalid),
            Err(FaroError::Validation(_))
        ));
        assert_eq!(db.current_hlc(), initial_hlc);

        let nan_scale = ThemeConfig {
            font_scale: f64::NAN,
            ..ThemeConfig::default()
        };
        assert!(matches!(
            ThemeRepo::save_theme(&db, &nan_scale),
            Err(FaroError::Validation(_))
        ));

        let saved = ThemeRepo::save_theme(
            &db,
            &ThemeConfig {
                preset_id: "sage-glass".to_string(),
                color_mode: ColorMode::Light,
                accent_color: "#10b981".to_string(),
                corner_radius: CornerRadius::Sharp,
                font_scale: 3.0,
                density: Density::Compact,
                visible_modules: VisibleModules::default(),
                glass_style: GlassStyle::Liquid,
                ambient_mode: AmbientMode::Silk,
            },
        )
        .unwrap();
        assert!((saved.font_scale - MAX_FONT_SCALE).abs() < f64::EPSILON);
        assert_eq!(ThemeRepo::load_theme(&db).unwrap(), saved);

        let sync_count: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM sync_ops WHERE entity_type = 'app_meta' AND entity_id = ?1",
                [THEME_CONFIG_META_KEY],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(sync_count, 1);
    }

    #[test]
    fn theme_repo_persists_local_appearance_without_sync_ops_and_clamps_ranges() {
        let db = FaroDb::open_in_memory().unwrap();
        assert_eq!(
            ThemeRepo::load_local_appearance(&db).unwrap(),
            LocalAppearanceConfig::default()
        );

        let mut styles = BTreeMap::new();
        styles.insert(
            "calendar".to_string(),
            WidgetStyle {
                opacity: 2.0,
                blur_px: 200.0,
                x: Some(10),
                y: Some(20),
                width: Some(400),
                height: Some(300),
                locked: false,
            },
        );
        let input = LocalAppearanceConfig {
            background_image_path: Some("  ".to_string()),
            background_blur_px: -5.0,
            background_dim_opacity: 1.8,
            window_opacity: -0.2,
            widget_styles: styles,
            sidebar_mode: SidebarMode::Collapsed,
            ..LocalAppearanceConfig::default()
        };

        let hlc_before = db.current_hlc();
        let saved = ThemeRepo::save_local_appearance(&db, &input).unwrap();
        assert_eq!(db.current_hlc(), hlc_before);
        assert_eq!(saved.background_image_path, None);
        assert!((saved.background_blur_px - 0.0).abs() < f64::EPSILON);
        assert!((saved.background_dim_opacity - 1.0).abs() < f64::EPSILON);
        assert!((saved.window_opacity - 0.0).abs() < f64::EPSILON);
        let cal = saved.widget_styles.get("calendar").unwrap();
        assert!((cal.opacity - 1.0).abs() < f64::EPSILON);
        assert!((cal.blur_px - 100.0).abs() < f64::EPSILON);

        assert_eq!(ThemeRepo::load_local_appearance(&db).unwrap(), saved);

        let total_sync_ops: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(total_sync_ops, 0);

        let bad = LocalAppearanceConfig {
            window_opacity: f64::NAN,
            ..LocalAppearanceConfig::default()
        };
        assert!(matches!(
            ThemeRepo::save_local_appearance(&db, &bad),
            Err(FaroError::Validation(_))
        ));

        let mut empty_key_styles = BTreeMap::new();
        empty_key_styles.insert("   ".to_string(), WidgetStyle::default());
        let bad_key = LocalAppearanceConfig {
            widget_styles: empty_key_styles,
            ..LocalAppearanceConfig::default()
        };
        assert!(matches!(
            ThemeRepo::save_local_appearance(&db, &bad_key),
            Err(FaroError::Validation(_))
        ));

        // Saving portable theme does not clobber local appearance and vice versa.
        let portable = ThemeConfig::from_preset("warm-paper").unwrap();
        ThemeRepo::save_theme(&db, &portable).unwrap();
        assert_eq!(ThemeRepo::load_local_appearance(&db).unwrap(), saved);
        assert_eq!(ThemeRepo::load_theme(&db).unwrap(), portable);
    }

    #[test]
    fn theme_config_defaults_glass_style_liquid_and_ambient_silk_on_legacy_json() {
        let legacy_json = r##"{
            "preset_id": "mist-light",
            "color_mode": "light",
            "accent_color": "#3b82f6",
            "corner_radius": "standard",
            "font_scale": 1.0,
            "density": "comfortable",
            "visible_modules": {
                "today": true,
                "next_7_days": true,
                "calendar": true,
                "eisenhower": true,
                "habits": true,
                "pomodoro": true
            }
        }"##;

        let imported = ThemeConfig::import_json(legacy_json).unwrap();
        assert_eq!(imported.glass_style, GlassStyle::Liquid);
        assert_eq!(imported.ambient_mode, AmbientMode::Silk);

        let custom = ThemeConfig {
            glass_style: GlassStyle::Frosted,
            ambient_mode: AmbientMode::Minimal,
            ..imported
        };
        let exported = custom.export_json();
        assert!(exported.contains(r#""glass_style": "frosted""#));
        assert!(exported.contains(r#""ambient_mode": "minimal""#));
        assert_eq!(ThemeConfig::import_json(&exported).unwrap(), custom);

        let db = FaroDb::open_in_memory().unwrap();
        let saved = ThemeRepo::save_theme(&db, &custom).unwrap();
        assert_eq!(saved.glass_style, GlassStyle::Frosted);
        assert_eq!(saved.ambient_mode, AmbientMode::Minimal);
        assert_eq!(ThemeRepo::load_theme(&db).unwrap(), custom);

        // Legacy "glow" deserializes cleanly as Aurora, and Aurora/Dots round-trip.
        let legacy_glow = ThemeConfig::import_json(r##"{"ambient_mode":"glow"}"##).unwrap();
        assert_eq!(legacy_glow.ambient_mode, AmbientMode::Aurora);
        let dots = ThemeConfig {
            ambient_mode: AmbientMode::Dots,
            ..custom
        };
        assert_eq!(
            ThemeConfig::import_json(&dots.export_json()).unwrap().ambient_mode,
            AmbientMode::Dots
        );
    }

    #[test]
    fn background_image_path_rejects_remote_urls_and_sanitizes_legacy_db_rows() {
        for bad in [
            "https://evil.example/bg.png",
            "http://evil.example/bg.png",
            "//evil.example/bg.png",
            r"\\server\share\bg.png",
            r"\\?\C:\bg.png",
            r"\\.\pipe\x",
            "ftp://evil.example/bg.png",
            "javascript:alert(1)",
            "file:///C:/wallpapers/forest.png",
            "data:text/html,<script>alert(1)</script>",
            "data:image/svg+xml;base64,PHN2Zz4=",
            "asset://evil.example/bg.png",
            "C:\\wallpapers\\forest.png\nbackground: url(https://evil.example/x)",
            "C:\\wallpapers\\forest.png\r\n",
            "C:\\wallpapers\\forest.png\0extra",
        ] {
            let cfg = LocalAppearanceConfig {
                background_image_path: Some(bad.to_string()),
                ..LocalAppearanceConfig::default()
            };
            assert!(
                matches!(cfg.normalized(), Err(FaroError::Validation(_))),
                "expected rejection for {bad:?}"
            );
        }

        for good in [
            r"C:\wallpapers\forest.png",
            "/home/demo/wallpapers/sky.webp",
            "data:image/png;base64,iVBORw0KGgo=",
            "asset://localhost/C%3A/wallpapers/forest.png",
        ] {
            let cfg = LocalAppearanceConfig {
                background_image_path: Some(good.to_string()),
                ..LocalAppearanceConfig::default()
            };
            assert_eq!(
                cfg.normalized().unwrap().background_image_path.as_deref(),
                Some(good)
            );
        }

        // Pre-existing unsafe DB values are stripped to None on load instead of failing startup.
        let db = FaroDb::open_in_memory().unwrap();
        let raw_bad = serde_json::json!({
            "background_image_path": "https://evil.example/tracker.png",
            "background_blur_px": 16.0,
            "background_dim_opacity": 0.0,
            "window_opacity": 0.8,
            "widget_styles": {},
            "sidebar_mode": "expanded"
        })
        .to_string();
        db.with_immediate_tx(|tx| upsert_meta(tx, LOCAL_APPEARANCE_META_KEY, &raw_bad, 1000))
            .unwrap();
        let loaded = ThemeRepo::load_local_appearance(&db).unwrap();
        assert_eq!(loaded.background_image_path, None);
    }

    #[test]
    fn local_appearance_home_layout_and_bubble_order_never_emit_sync_ops() {
        let db = FaroDb::open_in_memory().unwrap();
        let hlc_before = db.current_hlc();

        // Legacy row without home_layout/home_bubble_order defaults cleanly.
        let legacy_json = r#"{
            "background_image_path": null,
            "background_blur_px": 16.0,
            "background_dim_opacity": 0.0,
            "window_opacity": 0.8,
            "widget_styles": {},
            "sidebar_mode": "expanded"
        }"#;
        db.with_immediate_tx(|tx| upsert_meta(tx, LOCAL_APPEARANCE_META_KEY, legacy_json, 1000))
            .unwrap();
        let loaded_legacy = ThemeRepo::load_local_appearance(&db).unwrap();
        assert_eq!(loaded_legacy.home_layout, HomeLayout::Cockpit);
        assert!(loaded_legacy.home_bubble_order.is_empty());

        // Sanitization: trim, drop empty, deduplicate preserving order, cap at 20.
        let mut raw_order = vec![
            "  alpha  ".to_string(),
            "".to_string(),
            "   ".to_string(),
            "beta".to_string(),
            "alpha".to_string(),
        ];
        for i in 0..25 {
            raw_order.push(format!("item-{i}"));
        }
        let saved = ThemeRepo::save_local_appearance(
            &db,
            &LocalAppearanceConfig {
                home_layout: HomeLayout::Bubbles,
                home_bubble_order: raw_order,
                ..LocalAppearanceConfig::default()
            },
        )
        .unwrap();
        assert_eq!(saved.home_layout, HomeLayout::Bubbles);
        assert_eq!(saved.home_bubble_order.len(), 20);
        assert_eq!(saved.home_bubble_order[0], "alpha");
        assert_eq!(saved.home_bubble_order[1], "beta");
        assert_eq!(saved.home_bubble_order[2], "item-0");

        let reloaded = ThemeRepo::load_local_appearance(&db).unwrap();
        assert_eq!(reloaded, saved);

        let sync_ops: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_ops, 0);
        assert_eq!(db.current_hlc(), hlc_before);
    }
}
