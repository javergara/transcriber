//! Plays a file back, at any speed, keeping its pitch. Use from the main thread.
use cidre::{arc, av, cm, ns};
use std::path::Path;

pub struct Player {
    player: arc::R<av::Player>,
    speed: f32,
    playing: bool,
}

impl Player {
    pub fn open(path: &Path) -> Option<Self> {
        let url = ns::Url::with_fs_path_str(path.to_str()?, false);
        Some(Self { player: av::Player::with_url(&url), speed: 1.0, playing: false })
    }

    pub fn play(&mut self) {
        self.playing = true;
        self.player.set_rate(self.speed);
    }

    pub fn pause(&mut self) {
        self.playing = false;
        self.player.pause();
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
        if self.playing {
            self.player.set_rate(speed);
        }
    }

    /// Plays at another speed for a while, without changing the chosen one.
    pub fn hurry(&mut self, times: f32) {
        let rate = self.speed * times;
        if self.playing && (self.player.rate() - rate).abs() > 0.01 {
            self.player.set_rate(rate);
        }
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn position(&self) -> f64 {
        let t = self.player.current_time().as_secs();
        if t.is_finite() { t.max(0.0) } else { 0.0 }
    }

    pub fn seek(&mut self, seconds: f64) {
        let exact = cm::Time::zero();
        self.player.seek_to_time_with_tolerance(cm::Time::with_secs(seconds.max(0.0), 16_000), exact, exact);
    }
}
