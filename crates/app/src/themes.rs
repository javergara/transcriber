//! Themes: colours, type and corners, in formats others use too. They're read as they come: gpui-kit's JSON, and the
//! Base16 and Base24 schemes of tinted-theming.
use crate::i18n::{fill, tr};
use crate::ui::assets::THEMES;
use crate::ui::colour::{TEXT, contrast};
use anyhow::{Context as _, Result, ensure};
use gpui_kit::component::{ThemeConfig, ThemeConfigColors};
use gpui_kit::{Hsla, Rgba};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The look the app comes with.
pub const BASE: &str = "Transcriber";
const SCHEMA: &str = "https://github.com/longbridge/gpui-kit/raw/refs/heads/main/.theme-schema.json";

/// Something wrong with a file, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub path: PathBuf,
    pub line: Option<usize>,
    pub text: String,
}

impl Problem {
    pub fn new(path: &Path, line: Option<usize>, text: impl Into<String>) -> Self {
        Self { path: path.into(), line, text: text.into() }
    }

    pub fn shown(&self) -> String {
        let mut name = self.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // every skin has one of these
        if name == crate::skins::MANIFEST
            && let Some(folder) = self.path.parent().and_then(|p| p.file_name())
        {
            name = format!("{}/{name}", folder.to_string_lossy());
        }
        match self.line {
            Some(line) => format!("{name}, {} {line}: {}", tr("línea", "line"), self.text),
            None => format!("{name}: {}", self.text),
        }
    }
}

/// One appearance of a theme.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub name: String,
    pub dark: bool,
    pub author: Option<String>,
    /// The user's file it's in; none for those built in.
    pub path: Option<PathBuf>,
    /// As gpui-kit writes it: what isn't understood is kept, for when it's exported.
    pub config: Map<String, Value>,
}

/// The names of the colours a theme can set.
pub static COLOURS: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    let schema = schemars::schema_for!(ThemeConfigColors).to_value();
    schema["properties"].as_object().map(|p| p.keys().cloned().collect()).unwrap_or_default()
});

pub fn parse_colour(text: &str) -> Option<Hsla> {
    gpui_kit::component::try_parse_color(text).ok()
}

impl Theme {
    pub fn parsed(&self) -> ThemeConfig {
        serde_json::from_value(Value::Object(self.config.clone())).unwrap_or_default()
    }

    pub fn colour(&self, key: &str) -> Option<Hsla> {
        parse_colour(self.config.get("colors")?.get(key)?.as_str()?)
    }

    /// With some values changed: colours, or anything else a theme has, by its name there.
    pub fn with(mut self, changes: &Map<String, Value>) -> Self {
        for (key, value) in changes {
            if COLOURS.contains(key) {
                let colours = self.config.entry("colors").or_insert_with(|| json!({}));
                if let Some(colours) = colours.as_object_mut() {
                    colours.insert(key.clone(), value.clone());
                }
            } else {
                self.config.insert(key.clone(), value.clone());
            }
        }
        self
    }
}

/// A file with these themes, for any app that takes gpui-kit's.
pub fn write(name: &str, author: Option<&str>, themes: &[&Theme]) -> String {
    let configs: Vec<_> = themes.iter().map(|t| &t.config).collect();
    let mut set = json!({ "$schema": SCHEMA, "name": name, "themes": configs });
    if let Some(author) = author {
        set["author"] = author.into();
    }
    serde_json::to_string_pretty(&set).unwrap_or_default() + "\n"
}

pub fn is_theme_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["json", "yaml", "yml"].contains(&&*e.to_lowercase()))
}

/// Reads the themes in a file, of any of the formats understood.
pub fn read(name: &Path, bytes: &[u8]) -> Result<Vec<Theme>, Problem> {
    let text = std::str::from_utf8(bytes).map_err(|_| Problem::new(name, None, tr("no es texto", "isn't text")))?;
    let json = name.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let value: Value = if json {
        serde_json::from_str(text).map_err(|e| Problem::new(name, Some(e.line()), e.to_string()))?
    } else {
        serde_yaml_ng::from_str(text).map_err(|e| Problem::new(name, e.location().map(|l| l.line()), e.to_string()))?
    };
    let themes = if value.get("themes").is_some() { gpui_kit_themes(&value) } else { base16(&value).map(|t| vec![t]) };
    themes.map_err(|e| Problem::new(name, None, format!("{e:#}")))
}

fn gpui_kit_themes(set: &Value) -> Result<Vec<Theme>> {
    let author = set.get("author").and_then(Value::as_str).map(Into::into);
    let themes = set["themes"].as_array().context("themes: []?")?;
    ensure!(!themes.is_empty(), "{}", tr("no tiene ningún tema", "there are no themes in it"));
    let read = |t: &Value| {
        let config = t.as_object().context(tr("un tema no está bien escrito", "a theme isn't well formed"))?.clone();
        let parsed: ThemeConfig = serde_json::from_value(t.clone())?;
        ensure!(!parsed.name.is_empty(), "{}", tr("a un tema le falta el nombre", "a theme has no name"));
        for key in ["background", "foreground"] {
            let colour = config.get("colors").and_then(|c| c.get(key)).and_then(Value::as_str);
            let text =
                fill(tr("falta el color «{}», o no se entiende", "the colour “{}” is missing or isn't one"), key);
            ensure!(colour.and_then(|c| gpui_kit::component::try_parse_background(c).ok()).is_some(), "{text}");
        }
        Ok(Theme { name: parsed.name.to_string(), dark: parsed.mode.is_dark(), author: None, path: None, config })
    };
    let themes: Result<Vec<Theme>> = themes.iter().map(read).collect();
    Ok(themes?.into_iter().map(|t| Theme { author: Option::clone(&author), ..t }).collect())
}

/// A Base16 or Base24 scheme, its colours used as its styling guide says. `base00`–`base07` go from the background to the
/// strongest text; `base08`–`base0F` are red, orange, yellow, green, cyan, blue, purple and brown; `base12`–`base17`, in
/// Base24, the brighter ones.
fn base16(scheme: &Value) -> Result<Theme> {
    let unknown = || tr("no es un tema de gpui-kit, Base16 ni Base24", "isn't a gpui-kit, Base16 or Base24 theme");
    let field = |k: &str| scheme.get(k).and_then(Value::as_str);
    let palette = scheme.get("palette").unwrap_or(scheme); // older ones have the colours at the top
    let colour = |k: &str| {
        let text = palette.get(k)?.as_str()?.trim_start_matches('#');
        (text.len() == 6 && text.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", text.to_lowercase()))
    };
    let need = |n: usize| {
        let key = format!("base{n:02X}");
        colour(&key).with_context(unknown)
    };
    let b: Vec<String> = (0..16).map(need).collect::<Result<_>>()?;
    let name = field("name").or(field("scheme")).with_context(unknown)?;
    let light = |c: &str| Rgba::try_from(c).map(|c| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b).unwrap_or(0.0);
    let dark = match field("variant") {
        Some(v) => v != "light",
        None => light(&b[0]) < light(&b[5]),
    };
    let mut colors = json!({
        "background": b[0], "foreground": b[5],
        "muted.background": b[1], "muted.foreground": b[4],
        "border": b[2], "input.border": b[2],
        "secondary.background": b[1], "secondary.foreground": b[5],
        "accent.background": b[2], "accent.foreground": b[5],
        "primary.background": b[13], "primary.foreground": b[0],
        "danger.background": b[8],
        "list.active.background": format!("{}33", b[13]),
        "selection.background": format!("{}4d", b[13]),
        "base.red": b[8], "base.yellow": b[10], "base.green": b[11],
        "base.cyan": b[12], "base.blue": b[13], "base.magenta": b[14],
        "base.yellow.light": b[9],
    });
    for (key, from) in [
        ("base.red.light", "base12"),
        ("base.green.light", "base14"),
        ("base.cyan.light", "base15"),
        ("base.blue.light", "base16"),
        ("base.magenta.light", "base17"),
    ] {
        if let Some(c) = colour(from) {
            colors[key] = c.into();
        }
    }
    let config = json!({ "name": name, "mode": if dark { "dark" } else { "light" }, "colors": colors });
    let Value::Object(config) = config else { unreachable!() };
    Ok(Theme { name: name.into(), dark, author: field("author").map(Into::into), path: None, config })
}

/// The themes that come with the app, the app's own first.
pub fn built_in() -> &'static [Theme] {
    static ALL: LazyLock<Vec<Theme>> = LazyLock::new(|| {
        let mut all: Vec<Theme> = THEMES
            .iter()
            .filter(|f| f.0.ends_with(".json"))
            .flat_map(|(name, bytes)| read(Path::new(name), bytes).expect("checked by a test"))
            .collect();
        all.sort_by_key(|t| (!t.name.starts_with(BASE), t.name.to_lowercase()));
        all
    });
    &ALL
}

/// The app's own look.
pub fn base(dark: bool) -> &'static Theme {
    built_in().iter().find(|t| t.dark == dark && t.name.starts_with(BASE)).expect("built in")
}

/// How a colour and what it goes on do together, for whoever is making a theme: the ratio, and whether it's enough.
pub fn legibility(text: Hsla, on: Hsla) -> (f32, bool) {
    let ratio = contrast(text, on);
    (ratio, ratio >= TEXT)
}

#[cfg(test)]
mod tests {
    use super::{built_in, read, write};
    use std::path::Path;

    #[test]
    fn the_themes_built_in_are_whole() {
        assert!(built_in().len() >= 38);
        assert!(built_in()[0].name.starts_with("Transcriber"));
        for t in built_in() {
            let again = read(Path::new("x.json"), write("x", None, &[t]).as_bytes()).unwrap();
            assert_eq!(again[0].config, t.config);
        }
    }

    #[test]
    fn schemes_are_read_old_and_new() {
        let new = "system: base16\nname: Uno\nvariant: light\npalette:\n";
        let colours = |indent: &str, hash: &str| -> String {
            (0..16).map(|i| format!("{indent}base{i:02X}: \"{hash}{:02x}{:02x}{:02x}\"\n", 250 - i, i, i)).collect()
        };
        let t = read(Path::new("a.yaml"), (new.to_owned() + &colours("  ", "#")).as_bytes()).unwrap();
        assert_eq!((t[0].name.as_str(), t[0].dark), ("Uno", false));
        let old = "scheme: Dos\nauthor: Ana\n".to_owned() + &colours("", "");
        let t = read(Path::new("b.yml"), old.as_bytes()).unwrap();
        assert_eq!((t[0].name.as_str(), t[0].author.as_deref()), ("Dos", Some("Ana")));
    }

    #[test]
    fn what_isnt_a_theme_says_why() {
        let line = |name: &str, text: &str| read(Path::new(name), text.as_bytes()).unwrap_err();
        assert_eq!(line("a.json", "{\n\"themes\": [\n}").line, Some(3));
        assert!(line("a.json", r#"{"themes":[{"name":"x","mode":"dark","colors":{}}]}"#).text.contains("background"));
        assert!(line("a.yaml", "hola: 1").text.contains("Base16"));
        assert!(line("a.json", r##"{"themes":[]}"##).line.is_none());
    }

    /// With `TRANSCRIBER_SCHEMES=<a clone of tinted-theming/schemes>`, every scheme published.
    #[test]
    fn published_schemes_are_read() {
        let Some(folder) = std::env::var_os("TRANSCRIBER_SCHEMES") else { return };
        let mut n = 0;
        for system in ["base16", "base24"] {
            for f in std::fs::read_dir(Path::new(&folder).join(system)).unwrap() {
                let path = f.unwrap().path();
                if super::is_theme_file(&path) {
                    read(&path, &std::fs::read(&path).unwrap()).unwrap();
                    n += 1;
                }
            }
        }
        assert!(n > 600, "{n}");
    }
}
