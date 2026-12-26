use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DisplayMode {
    Fit,
    Fill,
    #[serde(other)]
    Stretch,
}

impl DisplayMode {
    // Fraction of the source visible across each axis, centered on the screen.
    pub fn uv_scale(self, width: u32, height: u32, source: [f32; 2]) -> [f32; 2] {
        let ratio = width as f32 * source[1] / (height as f32 * source[0]);
        match self {
            Self::Fit => [ratio.max(1.0), ratio.recip().max(1.0)],
            Self::Fill => [ratio.min(1.0), ratio.recip().min(1.0)],
            Self::Stretch => [1.0, 1.0],
        }
    }
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Config {
    pub video: Option<String>,
    pub image: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_mode: Option<DisplayMode>,
    pub fps: u32,
    pub fire_intensity: f32,
    pub butterflies: bool,
    pub twinkle_stars: bool,
    pub mouse_parallax: bool,
    pub pause_on_fullscreen: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            video: Some("wallpapers/loop.mp4".to_string()),
            image: "assets/bg.webp".to_string(),
            display_mode: None,
            fps: 30,
            fire_intensity: 1.0,
            butterflies: false,
            twinkle_stars: true,
            mouse_parallax: false,
            pause_on_fullscreen: true,
        }
    }
}

pub fn load_config(path: &Path) -> Config {
    match std::fs::read_to_string(path) {
        Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
        Err(_) => Config::default(),
    }
}

pub fn save_config(path: &Path, cfg: &Config) -> Result<(), String> {
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed to serialize config: {e}"))?;
    std::fs::write(path, json).map_err(|e| format!("Failed to write config: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_modes_preserve_or_stretch_aspect_ratio() {
        let square = [100.0, 100.0];
        assert_eq!(DisplayMode::Fit.uv_scale(200, 100, square), [2.0, 1.0]);
        assert_eq!(DisplayMode::Fit.uv_scale(100, 200, square), [1.0, 2.0]);
        assert_eq!(DisplayMode::Fill.uv_scale(200, 100, square), [1.0, 0.5]);
        assert_eq!(DisplayMode::Fill.uv_scale(100, 200, square), [0.5, 1.0]);
        assert_eq!(DisplayMode::Stretch.uv_scale(200, 100, square), [1.0, 1.0]);
        let legacy: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.display_mode, None);
    }
}
