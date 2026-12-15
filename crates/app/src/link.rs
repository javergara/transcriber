//! `transcriber://` links, which bring back the settings they were copied with. They never start listening, and never
//! contain files of this Mac.
use crate::settings::{Settings, Source, View};
use std::sync::Mutex;
use transcriber_core::language;
use transcriber_engine::models::{CATALOG, current_id};
use transcriber_engine::recogniser::Device;
use url::Url;

/// Links opened, until the window takes them.
pub static OPENED: Mutex<Vec<String>> = Mutex::new(vec![]);

const SOURCES: [(Source, &str); 4] =
    [(Source::Microphone, "mic"), (Source::App, "app"), (Source::Tab, "tab"), (Source::Media, "media")];

fn flag(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

pub fn write(s: &Settings, address: Option<&str>, position: f64) -> String {
    let mut url = Url::parse("transcriber://open").expect("a valid address");
    {
        let mut q = url.query_pairs_mut();
        let source = if address.is_some() { Source::Media } else { s.source };
        q.append_pair("source", SOURCES.iter().find(|x| x.0 == source).expect("all are listed").1);
        if let Some(address) = address {
            q.append_pair("media", address);
            if position >= 1.0 {
                q.append_pair("t", &format!("{position:.0}"));
            }
        }
        q.append_pair("pace", if s.play_along { "live" } else { "ahead" });
        q.append_pair("view", if s.view == View::Script { "script" } else { "timeline" });
        q.append_pair("wave", flag(s.waveform)).append_pair("line", flag(s.one_lane));
        q.append_pair("speakers", flag(s.speakers));
        q.append_pair("style", if s.options.clean { "clean" } else { "verbatim" });
        q.append_pair("lang", s.options.language.as_deref().unwrap_or("auto"));
        q.append_pair("speed", &s.speed.to_string());
        if !s.model.starts_with("added/") {
            q.append_pair("model", &s.model); // one of this Mac's own means nothing elsewhere
        }
        q.append_pair("device", if s.device == Device::Cpu { "cpu" } else { "gpu" });
        if let Some(to) = &s.translate_to {
            q.append_pair("translate", to);
        }
    }
    url.into()
}

/// Applies a link, ignoring what it doesn't know. Returns the sound's address and time, if it has them.
pub fn read(link: &str, s: &mut Settings) -> Option<(String, Option<f64>)> {
    let url = Url::parse(link).ok().filter(|u| u.scheme() == "transcriber")?;
    let (mut media, mut at) = (None, None);
    let known = |v: &str| language::name(v).map(|_| v.to_owned());
    for (key, value) in url.query_pairs() {
        let on = value == "1";
        match &*key {
            "source" => s.source = SOURCES.iter().find(|x| x.1 == value).map_or(s.source, |x| x.0),
            "media" => {
                media = Url::parse(&value).ok().filter(|u| matches!(u.scheme(), "https" | "http")).map(String::from)
            }
            "t" => at = value.parse().ok().filter(|t: &f64| t.is_finite() && *t >= 0.0),
            "pace" => s.play_along = value == "live",
            "view" => s.view = if value == "timeline" { View::Timeline } else { View::Script },
            "wave" => s.waveform = on,
            "line" => s.one_lane = on,
            "speakers" => s.speakers = on,
            "style" => s.options.clean = value == "clean",
            "lang" => s.options.language = known(&value),
            "translate" => s.translate_to = known(&value),
            "speed" => s.speed = value.parse().ok().filter(|v| (0.75..=3.0).contains(v)).unwrap_or(s.speed),
            "device" => s.device = if value == "cpu" { Device::Cpu } else { Device::Gpu },
            "model" => {
                let model = CATALOG.iter().find(|m| m.id == current_id(&value));
                s.model = model.map_or(s.model.clone(), |m| m.id.clone());
            }
            _ => {}
        }
    }
    media.map(|m| (m, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_brings_the_settings_back() {
        let mut s = Settings { source: Source::Media, view: View::Timeline, waveform: true, ..Default::default() };
        s.options.language = Some("es".into());
        (s.model, s.device, s.speed, s.translate_to) =
            ("cohere-transcribe-2.0/Q8_0".into(), Device::Cpu, 1.5, Some("en".into()));
        let link = write(&s, Some("https://a.b/c.mp3?x=1&y=2"), 120.4);
        let mut back = Settings::default();
        assert_eq!(read(&link, &mut back), Some(("https://a.b/c.mp3?x=1&y=2".into(), Some(120.0))));
        assert_eq!(back, s);
    }

    #[test]
    fn what_is_odd_is_ignored() {
        let mut s = Settings::default();
        assert_eq!(
            read("transcriber://open?media=file:///etc/passwd&speed=99&model=voice&lang=xx&zzz=1", &mut s),
            None
        );
        assert_eq!(s, Settings::default());
        assert_eq!(read("https://open?media=https://a.b/c.mp3", &mut s), None);
    }
}
