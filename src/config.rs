use std::path::Path;

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Config {
    pub video: Option<String>,
    pub image: String,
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
