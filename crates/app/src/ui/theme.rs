//! The look, in one place: what the theme and the skin in use come to, and the few pieces everything is made of.
use crate::fonts;
use crate::i18n::{fill, tr};
use crate::settings::{self, Appearance, Settings};
use crate::skins::{self, Library, Skin, Ui, limits};
use crate::themes::{self, Problem, Theme as Colours};
use crate::ui::assets;
use crate::ui::colour::{MARK, TEXT, contrast, over, readable};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Icon, Sizable, Theme, ThemeColor};
use gpui_kit::*;
use serde_json::Map;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub background: Hsla,
    /// Panels and wells set into the background.
    pub panel: Hsla,
    pub text: Hsla,
    pub faint: Hsla,
    /// The one colour for what matters most on a screen, and what is written on it.
    pub accent: Hsla,
    pub on_accent: Hsla,
    /// The accent as text, on the background.
    pub accent_text: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    /// What is being recorded, and what can't be undone.
    pub red: Hsla,
    pub on_red: Hsla,
    pub red_text: Hsla,
    pub green_text: Hsla,
}

/// What the theme and the skin in use come to.
#[derive(Clone)]
pub struct Look {
    pub palette: Palette,
    pub speakers: Vec<Hsla>,
    pub ui: Ui,
    /// The type of the transcript's words, if not the app's.
    pub transcript_font: Option<SharedString>,
    /// The picture behind the transcript, and how much of it shows.
    pub picture: Option<(Arc<Image>, f32)>,
    /// What couldn't be done as the skin or the theme asked.
    pub remarks: Vec<Problem>,
    /// The themes it's made of, for the light and the dark appearance, with the skin's changes.
    pub themes: [Colours; 2],
    pub dark: bool,
}

impl Global for Look {}

pub fn look(cx: &App) -> &Look {
    cx.global::<Look>()
}

pub fn palette(cx: &App) -> Palette {
    look(cx).palette
}

/// Whether the sidebar is on the right, and the details on the left.
pub fn is_mirrored(cx: &App) -> bool {
    look(cx).ui.sidebar_position == skins::Side::Right
}

/// The icon of a panel, by the side it's on.
pub fn panel_icon(right: bool) -> &'static str {
    if right { "panel-right" } else { "panel-left" }
}

/// Sizes of type.
pub const CAPTION: f32 = 11.5;
pub const SMALL: f32 = 12.0;
pub const NOTE: f32 = 12.5;
pub const DETAIL: f32 = 13.0;
pub const LABEL: f32 = 13.5;
pub const BODY: f32 = 14.0;
pub const HEADING: f32 = 15.0;
pub const DISPLAY: f32 = 22.0;

pub const BAR: f32 = 52.0;
/// Room for the window's buttons, in the bar they're on.
pub const BUTTONS: f32 = 84.0;

/// The measures in use, which every element asks for: only ever read and changed on the main thread.
#[derive(Clone, Default)]
struct Measures {
    /// How much bigger than usual the type, the corners and the spaces are.
    type_size: f32,
    corners: f32,
    spaces: f32,
    /// The skin's icons, and their paths.
    icons: HashMap<String, String>,
}

thread_local! {
    static NOW: RefCell<Measures> = RefCell::new(Measures { type_size: 1.0, corners: 1.0, spaces: 1.0, ..Default::default() });
}

/// A size of type, as the theme has it.
pub fn type_size(size: f32) -> Pixels {
    px(size * NOW.with_borrow(|m| m.type_size))
}

/// Space between or inside things, in quarters of the type's size, as tight as the skin has it.
pub fn space(quarters: f32) -> Rems {
    rems(quarters / 4.0 * NOW.with_borrow(|m| m.spaces))
}

/// The height of a row, which follows both.
pub fn row(height: f32) -> Pixels {
    NOW.with_borrow(|m| px((height * m.type_size * m.spaces).round().max(24.0)))
}

/// A corner's radius.
pub fn corner(radius: f32) -> Pixels {
    px(radius * NOW.with_borrow(|m| m.corners))
}

/// Set by opening the app with the option key held: the app's own look, whatever is chosen, until something else is.
static PLAIN: AtomicBool = AtomicBool::new(false);

pub fn start_plain() {
    PLAIN.store(true, Relaxed);
}

pub fn is_plain() -> bool {
    PLAIN.load(Relaxed)
}

thread_local!(static PREVIEW: Cell<Option<bool>> = const { Cell::new(None) });

/// Shows one appearance, light or dark, whatever the mode: the one a skin is being made for.
pub fn preview(dark: Option<bool>, cx: &mut App) {
    PREVIEW.set(dark);
    apply(None, cx);
}

/// Changes what is chosen and shows it.
pub fn choose(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    PLAIN.store(false, Relaxed);
    settings::change(cx, f);
    apply(None, cx);
}

/// Back to the look the app comes with.
pub fn choose_base(cx: &mut App) {
    choose(cx, |s| (s.skin, s.light_theme, s.dark_theme) = (None, None, None));
}

/// The skin in use.
pub fn skin<'a>(library: &'a Library, s: &Settings) -> Option<&'a Skin> {
    s.skin.as_ref().filter(|_| !is_plain()).and_then(|id| library.skin(id))
}

/// The themes that were chosen, for light and dark, and whether only one of them is to be used.
fn chosen(library: &Library, s: &Settings, remarks: &mut Vec<Problem>) -> ([Colours; 2], Option<bool>) {
    let skin = skin(library, s);
    let part = skin.map(|s| &s.manifest.theme);
    let mut only = match part.map(|p| (p.light_name.is_some(), p.dark_name.is_some())) {
        Some((true, false)) => Some(false),
        Some((false, true)) => Some(true),
        _ => None,
    };
    let mut pick = |dark: bool| {
        let mine = if dark { &s.dark_theme } else { &s.light_theme }.as_ref().filter(|_| !is_plain());
        let named = part.and_then(|p| if dark { p.dark_name.as_ref() } else { p.light_name.as_ref() });
        if mine.is_some() && only == Some(!dark) {
            only = None; // the user wants this one too
        }
        for name in [mine, named].into_iter().flatten() {
            match library.theme(name, skin) {
                Some(t) if t.dark == dark => return t.clone(),
                Some(_) => remarks.push(remark(
                    skin,
                    fill(
                        if dark {
                            tr("el tema «{}» no es oscuro", "the theme “{}” isn't dark")
                        } else {
                            tr("el tema «{}» no es claro", "the theme “{}” isn't light")
                        },
                        name,
                    ),
                )),
                None => remarks.push(remark(skin, fill(tr("no hay ningún tema «{}»", "there's no theme “{}”"), name))),
            }
        }
        themes::base(dark).clone()
    };
    let themes = [pick(false), pick(true)];
    let none = Map::new();
    let changes = |i: usize| skin.map_or(&none, |s| &s.custom[i]);
    let [light, dark] = themes;
    ([light.with(changes(0)), dark.with(changes(1))], only)
}

fn remark(skin: Option<&Skin>, text: String) -> Problem {
    let folder = skin.and_then(|s| s.folder.clone()).unwrap_or_default();
    Problem::new(&folder.join(skins::MANIFEST), None, text)
}

/// Applies what is chosen (and the system's appearance, if that's followed) to everything.
pub fn apply(window: Option<&mut Window>, cx: &mut App) {
    let s = settings::get(cx).clone();
    let dark = match s.appearance {
        Appearance::Light => false,
        Appearance::Dark => true,
        Appearance::System => {
            let now = window.map_or_else(|| cx.window_appearance(), |w| w.appearance());
            matches!(now, WindowAppearance::Dark | WindowAppearance::VibrantDark)
        }
    };
    let mut remarks = vec![];
    let library = skins::library(cx);
    let (themes, only) = chosen(library, &s, &mut remarks);
    let skin = skin(library, &s).cloned();
    let dark = only.or(PREVIEW.get()).unwrap_or(dark);
    let theme = themes[usize::from(dark)].clone();

    if let Some(skin) = &skin {
        add_fonts(skin, &mut remarks, cx);
    }
    let own = skin.as_ref().map_or(&[][..], |s| &s.families);
    let mut there = |name: Option<SharedString>| {
        let name = name?;
        if name.starts_with('.') || fonts::HERE.iter().chain(own).any(|f| f == name.as_ref()) {
            return Some(name);
        }
        remarks.push(remark(skin.as_ref(), fill(tr("no está la letra «{}»", "the font “{}” isn't here"), name)));
        None
    };
    let mut config = theme.parsed();
    config.font_family = there(config.font_family);
    config.mono_font_family = there(config.mono_font_family);
    let transcript_font = skin.as_ref().and_then(|s| s.manifest.transcript.font_family.clone());
    let transcript_font = there(transcript_font.map(Into::into));
    let within = |key: &str, value: f64| {
        let (least, most) = limits(key);
        value.clamp(least, most)
    };
    let size = within("font.size", config.font_size.map_or(f64::from(BODY), f64::from)) as f32;
    let radius = within("radius", config.radius.unwrap_or(6) as f64) as f32;
    let radius_lg = config.radius_lg.map_or(f64::from(radius) * 10.0 / 6.0, |r| within("radius.lg", r as f64)) as f32;

    let (palette, speakers) = Theme::update(cx, |t| {
        // a theme only sets what it has something to say about: the rest would stay as the last one left it
        t.font_family = ".SystemUIFont".into();
        t.mono_font_family = "Menlo".into();
        t.mono_font_size = px(13.);
        t.shadow = true;
        t.apply_config(&Rc::new(config));
        (t.font_size, t.radius, t.radius_lg) = (px(size), px(radius), px(radius_lg));
        let palette = settle(&mut t.colors, &theme);
        (palette, speakers(&t.colors, &palette, skin.as_ref()))
    });

    let ui = skin.as_ref().map(|s| s.manifest.ui.clone()).unwrap_or_default();
    let icons = skin.iter().flat_map(|s| s.icons().map(|(n, svg)| (n.to_owned(), assets::add_icon(s.stamp, n, svg))));
    let measures = Measures {
        type_size: size / BODY,
        corners: radius / 6.0,
        spaces: match ui.density {
            skins::Density::Compact => 0.75,
            skins::Density::Comfortable => 1.0,
            skins::Density::Spacious => 1.3,
        },
        icons: icons.collect(),
    };
    NOW.set(measures);
    let picture = skin.as_ref().and_then(|s| {
        let bytes = s.picture()?;
        let format = if bytes.starts_with(b"\x89PNG") { ImageFormat::Png } else { ImageFormat::Jpeg };
        let opacity = ui.background_opacity.unwrap_or(0.12);
        // the same picture, as long as its file is the same: it's decoded once
        let before = cx.try_global::<Look>().and_then(|l| l.picture.as_ref()).filter(|p| p.0.bytes == *bytes);
        let image = before.map_or_else(|| Arc::new(Image::from_bytes(format, bytes.clone())), |p| p.0.clone());
        Some((image, opacity))
    });
    cx.set_global(Look { palette, speakers, ui, transcript_font, picture, remarks, themes, dark });
    cx.refresh_windows();
}

/// Fonts are added once: there's no taking them away.
fn add_fonts(skin: &Skin, remarks: &mut Vec<Problem>, cx: &App) {
    thread_local!(static ADDED: RefCell<HashSet<u64>> = RefCell::default());
    if !ADDED.with_borrow_mut(|a| a.insert(skin.stamp)) {
        return;
    }
    for font in skin.fonts() {
        if let Err(e) = cx.text_system().add_fonts(vec![font.clone().into()]) {
            remarks.push(remark(Some(skin), format!("{}: {e:#}", tr("una letra no se puede usar", "a font won't do"))));
        }
    }
}

/// What is asked of a button's label, which is short and strong.
const LABEL_ON: f32 = 4.0;

/// Makes sure that everything can be read, whatever the theme, and returns the colours the app itself uses.
fn settle(c: &mut ThemeColor, theme: &Colours) -> Palette {
    let under = if theme.dark { black() } else { white() };
    let background = over(c.background, under);
    let text = readable(c.foreground, &[background], TEXT);
    // some themes have panels, or what is pointed at, too close to the text: those are brought nearer the background
    let behind = |colour: Hsla| {
        let colour = over(colour, background);
        let nearer = |i: i32| over(colour.opacity(1.0 - i as f32 / 20.0), background);
        (0..=20)
            .map(nearer)
            .find(|c| contrast(text, *c) >= TEXT && contrast(*c, background) <= 2.0)
            .unwrap_or(background)
    };
    let (panel, hover) = (behind(c.muted), behind(c.accent));
    // a theme's own colour for what is chosen, if its text reads on it; otherwise a hint of it
    let own = theme.colour("list.active.background").map(|s| over(s, background));
    let mut selected = own
        .filter(|s| contrast(text, *s) >= TEXT && contrast(*s, background) <= 2.0)
        .unwrap_or_else(|| behind(c.list_active));
    if contrast(selected, panel) < 1.1 {
        selected = behind(c.primary.opacity(0.22));
    }
    let accent = over(c.primary, background);
    let red = readable(c.danger, &[background], MARK);
    let p = Palette {
        background,
        panel,
        text,
        faint: readable(c.muted_foreground, &[background, panel, hover, selected], TEXT),
        accent,
        on_accent: readable(c.primary_foreground, &[accent, over(c.primary_hover, background)], LABEL_ON),
        accent_text: readable(theme.colour("link").unwrap_or(accent), &[background, selected], TEXT),
        hover,
        selected,
        red,
        on_red: readable(c.danger_foreground, &[red], LABEL_ON),
        red_text: readable(c.red, &[background, panel], TEXT),
        green_text: readable(c.green, &[background, panel], TEXT),
    };
    (c.foreground, c.muted_foreground) = (p.text, p.faint);
    (c.muted, c.accent) = (panel, hover);
    (c.primary_foreground, c.button_primary_foreground) = (p.on_accent, p.on_accent);
    (c.danger, c.danger_hover, c.danger_active, c.danger_foreground) = (red, red, red, p.on_red);
    (c.button_danger, c.button_danger_hover, c.button_danger_active, c.button_danger_foreground) =
        (red, red, red, p.on_red);
    c.accent_foreground = readable(c.accent_foreground, &[hover], TEXT);
    let secondary = [c.secondary, c.secondary_hover, c.secondary_active].map(|s| over(s, background));
    c.secondary_foreground = readable(c.secondary_foreground, &secondary, TEXT);
    c.button_secondary_foreground = readable(c.button_secondary_foreground, &secondary, TEXT);
    let buttons = [c.button, c.button_hover, c.button_active].map(|b| over(b, background));
    c.button_foreground = readable(c.button_foreground, &buttons, TEXT);
    let popover = over(c.popover, background);
    c.popover = popover;
    c.popover_foreground = readable(c.popover_foreground, &[popover], TEXT);
    c.caret = readable(c.caret, &[background], MARK);
    if contrast(over(c.switch, background), background) < 1.3 {
        c.switch = p.faint.opacity(0.5);
    }
    if contrast(c.switch_thumb, over(c.switch, background)) < 1.5 || contrast(c.switch_thumb, accent) < 1.5 {
        c.switch_thumb = readable(c.switch_thumb, &[over(c.switch, background), accent], 2.0);
    }
    p
}

/// Colours to tell speakers by, which can be read and aren't taken for one another.
fn speakers(c: &ThemeColor, p: &Palette, skin: Option<&Skin>) -> Vec<Hsla> {
    let fine = |c: Hsla| readable(c, &[p.background], TEXT);
    if let Some(own) = skin.map(|s| &s.speakers).filter(|s| !s.is_empty()) {
        return own.iter().map(|&c| fine(c)).collect();
    }
    let given = [c.blue, c.yellow, c.green_light, c.magenta, c.red_light, c.cyan, c.yellow_light, c.magenta_light];
    let mut out: Vec<Hsla> = vec![];
    for mut colour in given {
        colour = over(colour, p.background);
        colour.s = colour.s.max(0.3); // greys all look the same
        for _ in 0..24 {
            let apart = |o: &Hsla| {
                let d = (o.h - colour.h).abs();
                d.min(1.0 - d) >= 0.05
            };
            if out.iter().all(apart) {
                break;
            }
            colour.h = (colour.h + 0.045).fract();
        }
        out.push(colour);
    }
    out.into_iter().map(fine).collect()
}

pub fn icon(name: &str) -> Icon {
    let own = NOW.with_borrow(|m| m.icons.get(name).cloned());
    Icon::empty().path(own.unwrap_or_else(|| format!("icons/{name}.svg")))
}

/// A quiet button with just an icon, named by its tooltip.
pub fn icon_button(id: impl Into<ElementId>, name: &str, tip: impl Into<SharedString>) -> Button {
    Button::new(id).ghost().small().icon(icon(name)).tooltip(tip)
}

/// A screen's title.
pub fn title(text: impl Into<SharedString>) -> Div {
    div().text_size(type_size(DISPLAY)).font_weight(FontWeight::SEMIBOLD).child(text.into())
}

/// The small heading over a group.
pub fn heading(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(type_size(CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Secondary text.
pub fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(type_size(NOTE))
        .line_height(type_size(18.))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// A bordered group of rows.
pub fn card(cx: &App) -> Div {
    div().flex().flex_col().rounded(corner(8.)).border_1().border_color(cx.theme().border)
}

/// A small label for a fact or a state.
pub fn badge(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .py(px(1.))
        .rounded(corner(4.))
        .bg(cx.theme().muted)
        .text_size(type_size(CAPTION))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// A name with its value at the other end.
pub fn fact(name: impl Into<SharedString>, value: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex()
        .justify_between()
        .gap(space(4.))
        .text_size(type_size(DETAIL))
        .child(div().flex_none().text_color(cx.theme().muted_foreground).child(name.into()))
        .child(div().min_w_0().truncate().child(value.into()))
}

/// Things to click in a bar, which don't move the window.
pub fn controls() -> Div {
    div().flex().items_center().gap(space(2.)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// The empty part of a bar, which moves the window.
pub fn drag_area(id: &'static str) -> Stateful<Div> {
    div().id(id).on_mouse_down(MouseButton::Left, |e, window, _| {
        if e.click_count == 2 { window.titlebar_double_click() } else { window.start_window_move() }
    })
}

#[cfg(test)]
mod tests {
    use super::{Palette, settle, speakers};
    use crate::themes::{Theme, built_in, read};
    use crate::ui::colour::{MARK, TEXT, contrast, hex, over};
    use gpui_kit::component::{Theme as Applied, ThemeColor};
    use gpui_kit::{Hsla, white};
    use std::path::Path;
    use std::rc::Rc;

    fn applied(theme: &Theme) -> (ThemeColor, Palette, Vec<Hsla>) {
        let mut t = Applied::default();
        t.apply_config(&Rc::new(theme.parsed()));
        let p = settle(&mut t.colors, theme);
        let s = speakers(&t.colors, &p, None);
        (t.colors, p, s)
    }

    fn check(theme: &Theme) {
        let (c, p, speakers) = applied(theme);
        let reads = |text: Hsla, on: &[Hsla], least: f32, what: &str| {
            for on in on {
                let r = contrast(text, *on);
                assert!(r >= least - 0.01, "{}: {what} {} on {}: {r}", theme.name, hex(text), hex(*on));
            }
        };
        let all = [p.background, p.panel, p.hover, p.selected];
        reads(p.text, &all, TEXT, "text");
        reads(p.faint, &all, TEXT, "faint");
        reads(p.accent_text, &[p.background], TEXT, "accent");
        reads(p.red_text, &[p.background], TEXT, "red text");
        reads(p.green_text, &[p.background], TEXT, "green text");
        reads(p.on_accent, &[p.accent], 4.0, "button");
        // a recording is always seen, and so is how to stop it
        reads(p.red, &[p.background], MARK, "red");
        reads(p.on_red, &[p.red], 4.0, "stop");
        reads(c.popover_foreground, &[over(c.popover, p.background)], TEXT, "menu");
        for (i, s) in speakers.iter().enumerate() {
            reads(*s, &[p.background], TEXT, "speaker");
            assert!(speakers[..i].iter().all(|o| hex(*o) != hex(*s)), "{}: two speakers alike", theme.name);
        }
    }

    #[test]
    fn everything_can_be_read_in_every_theme() {
        built_in().iter().for_each(check);
        let Some(folder) = std::env::var_os("TRANSCRIBER_SCHEMES") else { return };
        for system in ["base16", "base24"] {
            for f in std::fs::read_dir(Path::new(&folder).join(system)).unwrap().flatten() {
                if crate::themes::is_theme_file(&f.path()) {
                    read(&f.path(), &std::fs::read(f.path()).unwrap()).unwrap().iter().for_each(check);
                }
            }
        }
    }

    #[test]
    fn our_own_theme_is_used_as_it_is() {
        for theme in &built_in()[..2] {
            let (c, p, speakers) = applied(theme);
            let is = |colour: Hsla, key: &str| assert_eq!(hex(colour), theme.config["colors"][key], "{key}");
            is(p.text, "foreground");
            is(p.faint, "muted.foreground");
            is(p.accent_text, "link");
            is(p.selected, "list.active.background");
            is(p.red, "danger.background");
            is(p.red_text, "base.red");
            is(p.green_text, "base.green");
            is(c.switch, "switch.background");
            assert_eq!(p.on_accent, white());
            let keys =
                ["blue", "yellow", "green.light", "magenta", "red.light", "cyan", "yellow.light", "magenta.light"];
            for (s, key) in speakers.iter().zip(keys) {
                is(*s, &format!("base.{key}"));
            }
        }
    }
}
