//! Appearance controls shared by the built-in assistant. Lets the assistant
//! switch the UI theme when the user asks in chat. Changes go through the
//! core's narrow appearance path so the setting is persisted, synced and
//! reflected in the UI. No mail-server access, no secrets involved.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::context::{Action, Audience};
use super::error::{ToolError, ToolErrorCode};
use super::spec::{Annotations, AudiencePolicy, ToolCall, ToolSpec, Tools};
use crate::{ThemeMode, ThemePalette};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppearanceSetInput {
    /// system, light or dark. Omit to keep the current mode.
    pub theme: Option<String>,
    /// A named palette (default, pine, github, vscode, dracula, catppuccin,
    /// solarized, nord, tokyo, blue, sand). Omit to keep the current palette.
    pub theme_palette: Option<String>,
    /// Accent color as `#rrggbb`, or empty string to use the palette default.
    /// Omit to keep the current accent.
    pub accent_color: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceSetOutput {
    pub theme: String,
    pub theme_palette: String,
    pub accent_color: String,
}

fn parse_theme(raw: &str) -> Result<ThemeMode, ToolError> {
    match raw.to_ascii_lowercase().as_str() {
        "system" => Ok(ThemeMode::System),
        "light" => Ok(ThemeMode::Light),
        "dark" => Ok(ThemeMode::Dark),
        _ => Err(ToolError::invalid(
            "theme",
            "expected system, light or dark",
        )),
    }
}

fn parse_palette(raw: &str) -> Result<ThemePalette, ToolError> {
    match raw.to_ascii_lowercase().as_str() {
        "default" => Ok(ThemePalette::Default),
        "pine" => Ok(ThemePalette::Pine),
        "github" => Ok(ThemePalette::Github),
        "vscode" => Ok(ThemePalette::Vscode),
        "dracula" => Ok(ThemePalette::Dracula),
        "catppuccin" => Ok(ThemePalette::Catppuccin),
        "solarized" => Ok(ThemePalette::Solarized),
        "nord" => Ok(ThemePalette::Nord),
        "tokyo" => Ok(ThemePalette::Tokyo),
        "blue" => Ok(ThemePalette::Blue),
        "sand" => Ok(ThemePalette::Sand),
        _ => Err(ToolError::invalid("themePalette", "unknown palette")),
    }
}

fn appearance_set(
    call: &ToolCall<'_>,
    input: AppearanceSetInput,
) -> Result<AppearanceSetOutput, ToolError> {
    if input.theme.is_none() && input.theme_palette.is_none() && input.accent_color.is_none() {
        return Err(ToolError::invalid(
            "input",
            "theme, themePalette or accentColor is required",
        ));
    }
    if let Some(color) = input.accent_color.as_deref() {
        if !color.is_empty() && !is_hex_color(color) {
            return Err(ToolError::invalid("accentColor", "expected #rrggbb"));
        }
    }

    let store = call
        .core
        .settings_store()
        .map_err(|_| ToolError::new(ToolErrorCode::Unavailable))?;
    let current = store.get()?.settings.appearance;
    let theme = match input.theme.as_deref() {
        Some(raw) => parse_theme(raw)?,
        None => current.theme,
    };
    let palette = match input.theme_palette.as_deref() {
        Some(raw) => parse_palette(raw)?,
        None => current.theme_palette,
    };
    let accent = input.accent_color.unwrap_or(current.accent_color);
    let appearance = crate::AppearanceSettings {
        theme,
        theme_palette: palette,
        accent_color: accent.clone(),
        ..current
    };
    let _ = call.core.apply_ai_appearance(appearance)?;
    Ok(AppearanceSetOutput {
        theme: theme_label(theme).to_owned(),
        theme_palette: palette_label(palette).to_owned(),
        accent_color: accent,
    })
}

fn theme_label(value: ThemeMode) -> &'static str {
    match value {
        ThemeMode::System => "system",
        ThemeMode::Light => "light",
        ThemeMode::Dark => "dark",
    }
}

fn palette_label(value: ThemePalette) -> &'static str {
    match value {
        ThemePalette::Default => "default",
        ThemePalette::Pine => "pine",
        ThemePalette::Github => "github",
        ThemePalette::Vscode => "vscode",
        ThemePalette::Dracula => "dracula",
        ThemePalette::Catppuccin => "catppuccin",
        ThemePalette::Solarized => "solarized",
        ThemePalette::Nord => "nord",
        ThemePalette::Tokyo => "tokyo",
        ThemePalette::Blue => "blue",
        ThemePalette::Sand => "sand",
    }
}

fn is_hex_color(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7
        && bytes[0] == b'#'
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b) || (b'A'..=b'F').contains(b))
}

pub(super) fn register(tools: &mut Tools) {
    let set = ToolSpec::new::<AppearanceSetInput, AppearanceSetOutput>(
        "appearance_set",
        "Change the app appearance",
        "Changes the interface theme, color palette or accent color after the user asks for it in \
         chat. Pass only the fields the user asked to change; omitted fields stay as they are. Use \
         theme for light/dark/system, themePalette for a named palette, accentColor for a custom \
         #rrggbb accent. This only touches local appearance settings; it cannot read mail or \
         change any account.",
        Annotations::WRITES_LOCAL,
    )
    .requires(&[Action::MailRead])
    .visible_to(Audience::BuiltinAgent, AudiencePolicy::DEFAULT)
    .visible_to(Audience::Mcp, AudiencePolicy::DEFAULT);
    tools.register(set, appearance_set);
}
