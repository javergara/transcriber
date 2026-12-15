//! Finding podcast episodes: in Apple's directory, or from a feed's address.
use crate::files;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub struct Podcast {
    pub id: Option<u64>,
    pub name: String,
    pub author: String,
    pub feed: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Episode {
    pub title: String,
    pub url: String,
    /// As published: only its day matters here.
    pub date: String,
    pub seconds: Option<f64>,
}

const MOST_TEXT: u64 = 32 << 20;
const MOST_AUDIO: u64 = 4 << 30;

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .user_agent("Transcriber/0.1")
        .build()
        .into()
}

fn text(request: ureq::RequestBuilder<ureq::typestate::WithoutBody>) -> Result<String> {
    Ok(request.call()?.into_body().with_config().limit(MOST_TEXT).read_to_string()?)
}

#[derive(Deserialize)]
struct Results {
    results: Vec<Found>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct Found {
    collection_id: Option<u64>,
    collection_name: Option<String>,
    artist_name: Option<String>,
    feed_url: Option<String>,
    track_name: Option<String>,
    episode_url: Option<String>,
    release_date: Option<String>,
    track_time_millis: Option<f64>,
}

pub fn search(term: &str) -> Result<Vec<Podcast>> {
    let request = agent().get("https://itunes.apple.com/search").query_pairs([
        ("media", "podcast"),
        ("entity", "podcast"),
        ("limit", "12"),
        ("term", term),
    ]);
    let found: Results = serde_json::from_str(&text(request)?)?;
    Ok(found
        .results
        .into_iter()
        .filter_map(|r| {
            let (name, author) = (r.collection_name?, r.artist_name.unwrap_or_default());
            Some(Podcast { id: r.collection_id, name, author, feed: r.feed_url? })
        })
        .collect())
}

/// Recent episodes, from Apple's directory if it has them, else from the feed.
pub fn episodes(podcast: &Podcast) -> Result<Vec<Episode>> {
    if let Some(id) = podcast.id {
        let id = id.to_string();
        let request = agent().get("https://itunes.apple.com/lookup").query_pairs([
            ("id", id.as_str()),
            ("entity", "podcastEpisode"),
            ("limit", "200"),
        ]);
        let found: Results = serde_json::from_str(&text(request)?)?;
        let all: Vec<Episode> = found
            .results
            .into_iter()
            .filter_map(|r| {
                Some(Episode {
                    title: r.track_name?,
                    url: r.episode_url?,
                    date: r.release_date.unwrap_or_default().chars().take(10).collect(),
                    seconds: r.track_time_millis.map(|ms| ms / 1000.0),
                })
            })
            .collect();
        if !all.is_empty() {
            return Ok(all);
        }
    }
    Ok(read_feed(&text(agent().get(&podcast.feed))?)?.1)
}

/// What an address leads to: a podcast's feed, or the sound itself.
pub fn from_address(url: &str) -> Result<(Podcast, Vec<Episode>)> {
    if is_audio(url) {
        let title = file_name(url);
        let episode = Episode { title: title.clone(), url: url.into(), date: String::new(), seconds: None };
        return Ok((Podcast { id: None, name: title, author: String::new(), feed: String::new() }, vec![episode]));
    }
    let (name, episodes) = read_feed(&text(agent().get(url))?)?;
    Ok((Podcast { id: None, name, author: String::new(), feed: url.into() }, episodes))
}

pub fn is_address(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

fn path_of(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

fn file_name(url: &str) -> String {
    path_of(url).rsplit('/').next().unwrap_or(url).into()
}

fn extension(url: &str) -> Option<&str> {
    let (_, ext) = path_of(url).rsplit_once('.')?;
    ["mp3", "m4a", "aac", "mp4", "wav", "flac", "mov", "aiff"].into_iter().find(|e| ext.eq_ignore_ascii_case(e))
}

fn is_audio(url: &str) -> bool {
    extension(url).is_some()
}

/// "1:02:03", "62:03" or "3723", in seconds.
fn duration(text: &str) -> Option<f64> {
    let total = text.trim().split(':').try_fold(0.0, |a, x| Some(a * 60.0 + x.parse::<f64>().ok()?))?;
    (total > 0.0).then_some(total)
}

fn read_feed(xml: &str) -> Result<(String, Vec<Episode>)> {
    let document = roxmltree::Document::parse(xml).context("that address isn't a podcast's feed")?;
    let channel =
        document.descendants().find(|n| n.has_tag_name("channel")).context("that address isn't a podcast's feed")?;
    let child = |n: roxmltree::Node, tag: &str| {
        n.children().find(|c| c.tag_name().name() == tag).and_then(|c| c.text()).unwrap_or_default().trim().to_owned()
    };
    let episodes = channel
        .children()
        .filter(|n| n.has_tag_name("item"))
        .filter_map(|item| {
            let url = item.children().find(|c| c.has_tag_name("enclosure"))?.attribute("url")?.to_owned();
            // "Tue, 09 Dec 2026 08:00:00 GMT"
            let date = child(item, "pubDate").split(' ').skip(1).take(3).collect::<Vec<_>>().join(" ");
            Some(Episode { title: child(item, "title"), url, date, seconds: duration(&child(item, "duration")) })
        })
        .collect();
    Ok((child(channel, "title"), episodes))
}

/// Downloads an episode (once), named after its title. `progress` gets bytes so far and in all (0 if not known), and
/// cancels by returning false.
pub fn fetch(title: &str, url: &str, mut progress: impl FnMut(u64, u64) -> bool) -> Result<PathBuf> {
    let key: String = Sha256::digest(url)[..8].iter().map(|b| format!("{b:02x}")).collect();
    let safe: String =
        title.chars().map(|c| if c.is_alphanumeric() || " -_.,".contains(c) { c } else { ' ' }).collect();
    let safe: String = safe.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    let name = if safe.is_empty() { "episode" } else { safe.trim_start_matches('.') };
    let path = folder().join(key).join(format!("{name}.{}", extension(url).unwrap_or("mp3")));
    if path.is_file() {
        return Ok(path);
    }
    let response = agent().get(url).call().context("couldn't download the episode")?;
    let total = response.body().content_length().unwrap_or(0);
    std::fs::create_dir_all(path.parent().context("no folder")?)?;
    let partial = path.with_extension("partial");
    let mut out = File::create(&partial)?;
    let mut body = response.into_body().into_with_config().limit(MOST_AUDIO).reader();
    let (mut buffer, mut got) = (vec![0; 1 << 18], 0);
    loop {
        let n = body.read(&mut buffer).context("the download was interrupted")?;
        if n == 0 {
            break;
        }
        out.write_all(&buffer[..n])?;
        got += n as u64;
        if !progress(got, total) {
            let _ = std::fs::remove_file(&partial);
            bail!("cancelled");
        }
    }
    if got < total {
        bail!("the download was interrupted");
    }
    std::fs::rename(partial, &path)?;
    Ok(path)
}

fn folder() -> PathBuf {
    files::folder().join("podcasts")
}

/// Deletes a downloaded episode (and nothing that isn't one).
pub fn delete(path: &Path) {
    if let Some(own) = path.parent().filter(|p| p.parent() == Some(&folder())) {
        let _ = std::fs::remove_dir_all(own);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_feed() {
        let xml = r#"<?xml version="1.0"?><rss xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel>
            <title>Radio</title><item><title>Uno &amp; dos</title><pubDate>Tue, 09 Dec 2026 08:00:00 GMT</pubDate>
            <itunes:duration>1:02:03</itunes:duration><enclosure url="https://a.b/c.mp3?x=1"/></item>
            <item><title>Sin audio</title></item></channel></rss>"#;
        let (name, episodes) = read_feed(xml).unwrap();
        assert_eq!((name.as_str(), episodes.len()), ("Radio", 1));
        let expected = Episode {
            title: "Uno & dos".into(),
            url: "https://a.b/c.mp3?x=1".into(),
            date: "09 Dec 2026".into(),
            seconds: Some(3723.0),
        };
        assert_eq!(episodes[0], expected);
        assert!(read_feed("<html></html>").is_err());
    }

    #[test]
    fn tells_sound_from_feeds() {
        assert!(is_audio("https://a.b/c.MP3?token=1"));
        assert!(!is_audio("https://a.b/feed.xml"));
        assert_eq!(duration("62:03"), Some(3723.0));
        assert_eq!(duration("x"), None);
    }
}
