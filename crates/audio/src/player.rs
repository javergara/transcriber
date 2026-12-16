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

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is ever heard: the file is silent, and muted too.
    fn silent(home: &Path) -> Player {
        let path = home.join("silencio.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut out = hound::WavWriter::create(&path, spec).unwrap();
        (0..160_000).for_each(|_| out.write_sample(0i16).unwrap());
        out.finalize().unwrap();
        let mut player = Player::open(&path).unwrap();
        player.player.set_muted(true);
        player
    }

    #[test]
    fn it_starts_still_at_the_beginning() {
        let home = tempfile::tempdir().unwrap();
        let p = silent(home.path());
        assert_eq!((p.is_playing(), p.position(), p.speed()), (false, 0.0, 1.0));
    }

    #[test]
    fn the_speed_chosen_waits_until_it_plays() {
        let home = tempfile::tempdir().unwrap();
        let mut p = silent(home.path());
        p.set_speed(1.5);
        p.hurry(3.0); // nor does hurrying start it
        assert_eq!((p.speed(), p.player.rate()), (1.5, 0.0));
        p.play();
        assert_eq!((p.is_playing(), p.player.rate()), (true, 1.5));
        p.hurry(2.0);
        assert_eq!((p.speed(), p.player.rate()), (1.5, 3.0)); // what was chosen is kept
        p.hurry(1.0);
        assert_eq!(p.player.rate(), 1.5);
        p.pause();
        assert_eq!((p.is_playing(), p.player.rate()), (false, 0.0));
    }
}
