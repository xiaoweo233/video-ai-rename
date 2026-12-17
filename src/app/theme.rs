//! 黑白灰主题：从 gpui-kit 的默认主题派生浅色 / 深色两套纯灰阶配色，
//! 并解析「跟随系统 / 浅色 / 深色」三态外观偏好。
//!
//! 只替换默认主题中的彩色 token，其余间距、圆角、字体沿用组件库默认值，
//! 这样应用界面始终通过 `cx.theme()` 语义 token 取色，不出现散落的 hex。

use std::rc::Rc;

use gpui_kit::component::theme::{Theme, ThemeConfig, ThemeMode, ThemeRegistry};
use gpui_kit::{App, WindowAppearance};

use crate::core::types::ThemePreference;

/// 把外观偏好解析为组件库实际使用的浅色 / 深色模式。
pub fn resolve(preference: ThemePreference, appearance: WindowAppearance) -> ThemeMode {
    match preference {
        ThemePreference::System => ThemeMode::from(appearance),
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::Dark => ThemeMode::Dark,
    }
}

/// 在 `gpui_kit::init` 之后注册黑白灰主题。
pub fn install(cx: &mut App) {
    let registry = ThemeRegistry::global(cx);
    let light = Rc::new(grayscale(registry.default_light_theme(), false));
    let dark = Rc::new(grayscale(registry.default_dark_theme(), true));
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
}

/// 外观偏好的中文名称，供界面与提示文案复用。
pub fn preference_label(preference: ThemePreference) -> &'static str {
    match preference {
        ThemePreference::System => "跟随系统",
        ThemePreference::Light => "浅色",
        ThemePreference::Dark => "深色",
    }
}

/// 应用一个外观偏好；`System` 时使用当前系统外观。
pub fn apply(preference: ThemePreference, appearance: WindowAppearance, cx: &mut App) {
    Theme::change(resolve(preference, appearance), None, cx);
}

/// 复制默认主题并只改写彩色 token，得到纯黑白灰主题。
fn grayscale(base: &ThemeConfig, dark: bool) -> ThemeConfig {
    let mut value = serde_json::to_value(base).expect("默认主题应可序列化");
    let object = value.as_object_mut().expect("主题应为 JSON 对象");
    object.insert(
        "name".into(),
        serde_json::Value::String(if dark { "黑白灰 · 深色" } else { "黑白灰 · 浅色" }.into()),
    );
    object.insert("is_default".into(), serde_json::Value::Bool(false));
    let colors = value
        .get_mut("colors")
        .and_then(|colors| colors.as_object_mut())
        .expect("主题应包含 colors");
    for (key, color) in overrides(dark) {
        colors.insert((*key).to_owned(), serde_json::Value::String((*color).to_owned()));
    }
    serde_json::from_value(value).expect("灰阶主题应符合 ThemeConfig 结构")
}

/// 默认主题中所有带色相的 token，统一替换为 neutral 灰阶。
fn overrides(dark: bool) -> &'static [(&'static str, &'static str)] {
    if dark {
        DARK_OVERRIDES
    } else {
        LIGHT_OVERRIDES
    }
}

const LIGHT_OVERRIDES: &[(&str, &str)] = &[
    ("chart.1", "neutral-200"),
    ("chart.2", "neutral-300"),
    ("chart.3", "neutral-400"),
    ("chart.4", "neutral-500"),
    ("chart.5", "neutral-600"),
    ("chart.bullish", "neutral-700"),
    ("chart.bearish", "neutral-500"),
    ("danger.background", "neutral-900"),
    ("danger.foreground", "neutral-50"),
    ("drag.border", "neutral-400"),
    ("drop_target.background", "neutral-300/40"),
    ("info.background", "neutral-600"),
    ("info.foreground", "neutral-50"),
    ("list.active.background", "neutral-200/60"),
    ("list.active.border", "neutral-500"),
    ("list.highlight.foreground", "neutral-900"),
    ("selection.background", "neutral-900/20"),
    ("success.background", "neutral-700"),
    ("success.foreground", "neutral-50"),
    ("table.active.background", "neutral-200/60"),
    ("table.active.border", "neutral-500"),
    ("warning.background", "neutral-500"),
    ("warning.foreground", "neutral-50"),
    ("base.red", "neutral-700"),
    ("base.red.light", "neutral-400"),
    ("base.green", "neutral-700"),
    ("base.green.light", "neutral-400"),
    ("base.blue", "neutral-700"),
    ("base.blue.light", "neutral-400"),
    ("base.yellow", "neutral-600"),
    ("base.yellow.light", "neutral-400"),
    ("base.magenta", "neutral-700"),
    ("base.magenta.light", "neutral-400"),
    ("base.cyan", "neutral-700"),
    ("base.cyan.light", "neutral-400"),
];

const DARK_OVERRIDES: &[(&str, &str)] = &[
    ("chart.1", "neutral-200"),
    ("chart.2", "neutral-300"),
    ("chart.3", "neutral-400"),
    ("chart.4", "neutral-500"),
    ("chart.5", "neutral-600"),
    ("chart.bullish", "neutral-300"),
    ("chart.bearish", "neutral-500"),
    ("danger.background", "neutral-100"),
    ("danger.foreground", "neutral-950"),
    ("drag.border", "neutral-500"),
    ("drop_target.background", "neutral-500/30"),
    ("info.background", "neutral-500"),
    ("info.foreground", "neutral-950"),
    ("list.active.background", "neutral-700/40"),
    ("list.active.border", "neutral-500"),
    ("list.highlight.foreground", "neutral-100"),
    ("selection.background", "neutral-100/20"),
    ("success.background", "neutral-300"),
    ("success.foreground", "neutral-950"),
    ("table.active.background", "neutral-700/40"),
    ("table.active.border", "neutral-500"),
    ("warning.background", "neutral-400"),
    ("warning.foreground", "neutral-950"),
    ("base.red", "neutral-300"),
    ("base.red.light", "neutral-500"),
    ("base.green", "neutral-300"),
    ("base.green.light", "neutral-500"),
    ("base.blue", "neutral-300"),
    ("base.blue.light", "neutral-500"),
    ("base.yellow", "neutral-300"),
    ("base.yellow.light", "neutral-500"),
    ("base.magenta", "neutral-300"),
    ("base.magenta.light", "neutral-500"),
    ("base.cyan", "neutral-300"),
    ("base.cyan.light", "neutral-500"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::Settings;

    #[test]
    fn preference_resolves_three_states() {
        assert_eq!(resolve(ThemePreference::System, WindowAppearance::Dark), ThemeMode::Dark);
        assert_eq!(resolve(ThemePreference::System, WindowAppearance::Light), ThemeMode::Light);
        assert_eq!(resolve(ThemePreference::Light, WindowAppearance::Dark), ThemeMode::Light);
        assert_eq!(resolve(ThemePreference::Dark, WindowAppearance::Light), ThemeMode::Dark);
    }

    #[test]
    fn palette_overrides_are_all_neutral() {
        for (key, color) in LIGHT_OVERRIDES.iter().chain(DARK_OVERRIDES.iter()) {
            assert!(color.starts_with("neutral-"), "{key} 仍不是灰阶：{color}");
        }
    }

    #[test]
    fn old_settings_default_to_system_appearance() {
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value.as_object_mut().unwrap().remove("themePreference");
        let settings: Settings = serde_json::from_value(value).unwrap();
        assert_eq!(settings.theme_preference, ThemePreference::System);
    }

    #[test]
    fn preference_round_trips_in_settings_json() {
        for preference in [ThemePreference::System, ThemePreference::Light, ThemePreference::Dark] {
            let mut settings = Settings::default();
            settings.theme_preference = preference;
            let text = serde_json::to_string(&settings).unwrap();
            let loaded: Settings = serde_json::from_str(&text).unwrap();
            assert_eq!(loaded.theme_preference, preference);
        }
    }

    #[test]
    fn grayscale_keeps_defaults_and_renames_theme() {
        let base: ThemeConfig = serde_json::from_value(serde_json::json!({
            "name": "Default Light",
            "mode": "light",
            "colors": { "background": "white", "danger.background": "red-500" }
        }))
        .unwrap();
        let monochrome = grayscale(&base, false);
        assert_eq!(monochrome.name.as_ref(), "黑白灰 · 浅色");
        assert!(!monochrome.is_default);
        assert_eq!(monochrome.mode, ThemeMode::Light);
        let colors = serde_json::to_value(&monochrome).unwrap()["colors"].clone();
        assert_eq!(colors["danger.background"], "neutral-900");
    }
}
