//! Making a skin by eye: each change is written to its `skin.toml` and shown at once in the main window.
use crate::fonts;
use crate::i18n::{fill, tr};
use crate::skins::{self, Density, Home, Label, Place, Side, Skin, Wave, library, limits};
use crate::themes;
use crate::ui::appearance::{export_skin, save_as, tell};
use crate::ui::assets::ICONS;
use crate::ui::colour::hex;
use crate::ui::home::choice;
use crate::ui::theme::{self, card, heading, icon, icon_button, note};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::component::{ActiveTheme, Disableable, Selectable, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use toml_edit::Value;

/// Colours by their name in a theme, what they're for, and what they're read on, if they're text.
const COLOURS: [(&str, &str, &str, Option<&str>); 11] = [
    ("background", "Fondo", "Background", None),
    ("foreground", "Texto", "Text", Some("background")),
    ("muted.background", "Paneles", "Panels", None),
    ("muted.foreground", "Texto secundario", "Secondary text", Some("background")),
    ("border", "Bordes", "Borders", None),
    ("primary.background", "Principal", "Main colour", None),
    ("primary.foreground", "Texto sobre el principal", "Text on the main colour", Some("primary.background")),
    ("accent.background", "Al señalar", "Pointed at", None),
    ("list.active.background", "Elegido", "Chosen", None),
    ("link", "Detalles en color", "Details in colour", Some("background")),
    ("danger.background", "Grabar y borrar", "Record and delete", None),
];

/// Changes to the same thing closer than this are undone together.
const TOGETHER: Duration = Duration::from_millis(1500);
/// While a colour is being dragged, how often it's written.
const SETTLE: Duration = Duration::from_millis(80);

pub struct SkinEditor {
    id: String,
    /// The colours are those of the dark appearance.
    dark: bool,
    name: Entity<InputState>,
    author: Entity<InputState>,
    pickers: Vec<Entity<ColorPickerState>>,
    speakers: Vec<Entity<ColorPickerState>>,
    /// The file as it was before each change.
    before: Vec<String>,
    last: Option<(Vec<String>, Instant)>,
    /// A colour that has been chosen but not written yet.
    waiting: Option<(Vec<String>, Value)>,
    fonts: Vec<String>,
}

impl EventEmitter<DismissEvent> for SkinEditor {}

impl SkinEditor {
    pub fn new(id: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let manifest = library(cx).skin(&id).map(|s| s.manifest.clone()).unwrap_or_default();
        let field =
            |value: String, hint: &'static str, key: &'static str, window: &mut Window, cx: &mut Context<Self>| {
                let input = cx.new(|cx| InputState::new(window, cx).default_value(value).placeholder(hint));
                cx.subscribe_in(&input, window, move |this, input, e: &InputEvent, window, cx| {
                    if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        let text = input.read(cx).value().trim().to_owned();
                        let Some(now) = this.skin(cx).map(|s| s.manifest) else { return };
                        let now = if key == "name" { now.name } else { now.author.unwrap_or_default() };
                        if text != now && !(key == "name" && text.is_empty()) {
                            this.set(&[key], (!text.is_empty()).then(|| text.into()), window, cx);
                        }
                    }
                })
                .detach();
                input
            };
        let name = field(manifest.name, tr("Nombre", "Name"), "name", window, cx);
        let author = field(manifest.author.unwrap_or_default(), tr("Tu nombre", "Your name"), "author", window, cx);
        let own = library(cx).skin(&id).map(|s| s.families.clone()).unwrap_or_default();
        let fonts = own.into_iter().chain(fonts::HERE.iter().cloned()).collect();
        let dark = theme::look(cx).dark;
        let mut this = Self {
            id,
            dark,
            name,
            author,
            pickers: vec![],
            speakers: vec![],
            before: vec![],
            last: None,
            waiting: None,
            fonts,
        };
        this.show(dark, window, cx);
        this
    }

    fn skin(&self, cx: &App) -> Option<Skin> {
        library(cx).skin(&self.id).cloned()
    }

    /// Shows the colours of one appearance, here and in the main window.
    fn show(&mut self, dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(window, cx);
        self.dark = dark;
        theme::preview(Some(dark), cx);
        self.dark = theme::look(cx).dark; // a skin may only have one
        self.pick_up(window, cx);
    }

    /// Makes the colour fields again, from the colours there are now.
    fn pick_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let look = theme::look(cx).clone();
        let colours = look.themes[usize::from(self.dark)].clone();
        let mut field = |value: Hsla, path: Vec<String>, index: Option<usize>, cx: &mut Context<Self>| {
            let state = cx.new(|cx| ColorPickerState::new(window, cx).default_value(value));
            cx.subscribe_in(&state, window, move |this, _, e: &ColorPickerEvent, window, cx| {
                let ColorPickerEvent::Change(Some(colour)) = e else { return };
                let value = match index {
                    None => Value::from(hex(*colour)),
                    Some(i) => {
                        let mut all: Vec<String> = theme::look(cx).speakers.iter().map(|c| hex(*c)).collect();
                        all[i] = hex(*colour);
                        Value::from_iter(all)
                    }
                };
                this.set_soon(path.clone(), value, window, cx);
            })
            .detach();
            state
        };
        let part = if self.dark { "dark" } else { "light" };
        self.pickers = COLOURS
            .iter()
            .map(|(key, ..)| {
                let p = &look.palette;
                // what it comes to, for those the theme leaves unsaid
                let value = colours.colour(key).unwrap_or(match *key {
                    "link" => p.accent_text,
                    "danger.background" => p.red,
                    "primary.foreground" => p.on_accent,
                    _ => p.accent,
                });
                let path = ["theme", "custom", part, key].map(str::to_owned).to_vec();
                field(value, path, None, cx)
            })
            .collect();
        let path = || ["transcript", "speakers"].map(str::to_owned).to_vec();
        self.speakers = look.speakers.iter().enumerate().map(|(i, c)| field(*c, path(), Some(i), cx)).collect();
        cx.notify();
    }

    fn set_soon(&mut self, path: Vec<String>, value: Value, window: &mut Window, cx: &mut Context<Self>) {
        if self.waiting.as_ref().is_some_and(|w| w.0 != path) {
            self.flush(window, cx);
        }
        if self.waiting.replace((path, value)).is_none() {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(SETTLE).await;
                let _ = this.update_in(cx, |this, window, cx| this.flush(window, cx));
            })
            .detach();
        }
    }

    fn flush(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((path, value)) = self.waiting.take() {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            self.set(&path, Some(value), window, cx);
        }
    }

    /// What is still to be written, written.
    pub fn finish(&mut self, cx: &mut Context<Self>) {
        if let (Some((path, value)), Some(skin)) = (self.waiting.take(), self.skin(cx)) {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            if let Err(e) = skins::change(&skin, &path, Some(value)) {
                eprintln!("couldn't change the skin: {e:#}");
            }
            skins::reload(cx);
        }
    }

    fn text(&self, cx: &App) -> Option<(PathBuf, String)> {
        let file = library(cx).skin(&self.id)?.folder.as_ref()?.join(skins::MANIFEST);
        let text = std::fs::read_to_string(&file).ok()?;
        Some((file, text))
    }

    fn set(&mut self, path: &[&str], value: Option<Value>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(skin), Some((_, text))) = (self.skin(cx), self.text(cx)) else { return };
        if let Err(e) = skins::change(&skin, path, value) {
            return tell(format!("{e:#}"), window, cx);
        }
        let path: Vec<String> = path.iter().map(|p| (*p).to_owned()).collect();
        let goes_on = self.last.as_ref().is_some_and(|(last, at)| *last == path && at.elapsed() < TOGETHER);
        if !goes_on {
            self.before.push(text);
        }
        self.last = Some((path, Instant::now()));
        skins::reload(cx);
        cx.notify();
    }

    /// Takes a value back to what the theme has, or the app.
    fn reset(&mut self, path: &[&str], window: &mut Window, cx: &mut Context<Self>) {
        self.flush(window, cx);
        self.last = None;
        self.set(path, None, window, cx);
        self.pick_up(window, cx);
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(window, cx);
        let (Some((file, _)), Some(before)) = (self.text(cx), self.before.pop()) else { return };
        if let Err(e) = transcriber_engine::files::write(&file, before.as_bytes()) {
            return tell(format!("{e:#}"), window, cx);
        }
        self.last = None;
        skins::reload(cx);
        self.pick_up(window, cx);
    }

    /// Brings a file into the skin, and does something with the skin then.
    fn bring(
        &mut self,
        to: impl Fn(&str) -> Option<String> + 'static,
        then: impl FnOnce(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let Some(path) = paths.first() else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                let Some(name) = to(&extension) else {
                    return tell(tr("Ese archivo no sirve aquí", "That file won't do here"), window, cx);
                };
                let Some(folder) = this.skin(cx).and_then(|s| s.folder) else { return };
                let done = std::fs::read(path)
                    .map_err(Into::into)
                    .and_then(|bytes| transcriber_engine::files::write(&folder.join(&name), &bytes));
                match done {
                    Ok(()) => then(this, name, window, cx),
                    Err(e) => tell(format!("{e:#}"), window, cx),
                }
                skins::reload(cx);
                // said here, where it can be seen
                if let Some(wrong) = this.skin(cx).and_then(|s| s.warnings.first().cloned()) {
                    tell(wrong.shown(), window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- the pieces

    fn line(&self, name: &'static str, control: impl IntoElement) -> Div {
        div()
            .flex()
            .items_center()
            .gap(theme::space(3.))
            .min_h(px(34.))
            .child(div().flex_1().min_w_0().child(name))
            .child(control)
    }

    fn undo_one(&self, id: String, path: &[&'static str], cx: &mut Context<Self>) -> Button {
        let path = path.to_vec();
        icon_button(SharedString::from(id), "rotate-ccw", tr("Como estaba en el tema", "As the theme has it"))
            .on_click(cx.listener(move |this, _, window, cx| this.reset(&path, window, cx)))
    }

    /// One of a few options, which is what the skin has for `key`.
    fn options<T: Copy + PartialEq + 'static>(
        &self,
        key: &'static str,
        now: T,
        all: &[(T, &'static str, &'static str, String)],
        cx: &mut Context<Self>,
    ) -> Div {
        let first = all[0].0;
        div().flex().gap(theme::space(1.)).children(all.iter().map(|(value, es, en, written)| {
            let (value, written) = (*value, written.clone());
            let id = SharedString::from(format!("{key}-{written}"));
            Button::new(id).small().ghost().label(tr(es, en)).selected(value == now).on_click(cx.listener(
                move |this, _, window, cx| {
                    let new = (value != first).then(|| Value::from(written.as_str()));
                    this.set(&["ui", key], new, window, cx);
                },
            ))
        }))
    }

    fn number(&self, key: &'static str, now: f64, step: f64, cx: &mut Context<Self>) -> Div {
        let (least, most) = limits(key);
        let button = |id: &'static str, symbol: &'static str, by: f64| {
            let to = (now + by).clamp(least, most);
            let button = Button::new(SharedString::from(format!("{key}{id}"))).small().ghost().icon(icon(symbol));
            button.disabled(to == now).on_click(cx.listener(move |this, _, window, cx| {
                this.set(&["theme", "custom", key], Some(Value::from(to as i64)), window, cx);
            }))
        };
        div()
            .flex()
            .items_center()
            .child(button("-less", "minus", -step))
            .child(div().w(px(26.)).text_center().child(format!("{now:.0}")))
            .child(button("-more", "plus", step))
    }

    fn font(&self, id: &'static str, now: Option<String>, path: &[&'static str], cx: &mut Context<Self>) -> AnyElement {
        let (editor, fonts, path) = (cx.entity(), self.fonts.clone(), path.to_vec());
        let usual = tr("La habitual", "The usual one");
        Button::new(id)
            .small()
            .outline()
            .label(now.clone().unwrap_or_else(|| usual.into()))
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let set = |font: Option<String>| {
                    let (editor, path) = (editor.clone(), path.clone());
                    move |window: &mut Window, cx: &mut App| {
                        editor.update(cx, |e, cx| e.set(&path, font.clone().map(Into::into), window, cx));
                    }
                };
                let menu = choice(menu.scrollable(true).max_h(px(380.)), usual, now.is_none(), set(None)).separator();
                fonts
                    .iter()
                    .fold(menu, |menu, f| choice(menu, f.clone(), now.as_ref() == Some(f), set(Some(f.clone()))))
            })
            .into_any_element()
    }

    fn start_from(&self, dark: bool, now: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let library = library(cx);
        let own = library.skin(&self.id).into_iter().flat_map(|s| &s.themes);
        let all = own.chain(&library.themes).chain(themes::built_in()).filter(|t| t.dark == dark);
        let mut names: Vec<String> = all.map(|t| t.name.clone()).collect();
        names.dedup();
        let editor = cx.entity();
        let none = tr("Ninguno", "None");
        Button::new(if dark { "start-dark" } else { "start-light" })
            .small()
            .outline()
            .label(now.clone().unwrap_or_else(|| none.into()))
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let set = |name: Option<String>| {
                    let editor = editor.clone();
                    move |window: &mut Window, cx: &mut App| {
                        editor.update(cx, |e, cx| {
                            let key = if dark { "dark_name" } else { "light_name" };
                            e.set(&["theme", key], name.clone().map(Into::into), window, cx);
                            e.show(e.dark, window, cx);
                        });
                    }
                };
                let menu = choice(menu.scrollable(true).max_h(px(380.)), none, now.is_none(), set(None)).separator();
                names.iter().fold(menu, |m, n| choice(m, n.clone(), now.as_ref() == Some(n), set(Some(n.clone()))))
            })
            .into_any_element()
    }

    fn colours(&self, skin: &Skin, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme_now = theme::look(cx).themes[usize::from(self.dark)].clone();
        let part = if self.dark { "dark" } else { "light" };
        let rows = COLOURS.iter().zip(&self.pickers).map(|(&(key, es, en, on), state)| {
            let legibility = on.and_then(|on| {
                let (ratio, fine) = themes::legibility(theme_now.colour(key)?, theme_now.colour(on)?);
                let ratio = fill("{}:1", format!("{ratio:.1}").replace('.', tr(",", ".")));
                let text = if fine {
                    ratio
                } else {
                    fill(tr("{}: se recomienda 4,5:1, y se ajusta", "{}: 4.5:1 is advised, so it's adjusted"), ratio)
                };
                let shown = note(text, cx);
                Some(if fine { shown } else { shown.text_color(theme::palette(cx).red_text) })
            });
            let changed = skin.custom[usize::from(self.dark)].contains_key(key);
            let reset = self.undo_one(format!("reset-{key}"), &["theme", "custom", part, key], cx);
            let picker = ColorPicker::new(state).small().anchor(Anchor::TopRight).accessibility_label(tr(es, en));
            self.line(
                tr(es, en),
                div()
                    .flex()
                    .items_center()
                    .gap(theme::space(2.))
                    .children(legibility)
                    .when(changed, |d| d.child(reset))
                    .child(picker),
            )
        });
        let rows: Vec<Div> = rows.collect();
        let own = !skin.speakers.is_empty();
        let reset = self.undo_one("reset-speakers".into(), &["transcript", "speakers"], cx);
        let speakers = self.speakers.iter().map(|s| ColorPicker::new(s).small().anchor(Anchor::TopRight));
        let speakers = div().flex().items_center().gap(theme::space(1.)).children(speakers.collect::<Vec<_>>());
        card(cx)
            .px(theme::space(4.))
            .py(theme::space(2.))
            .children(rows)
            .child(self.line(tr("Hablantes", "Speakers"), speakers.when(own, |d| d.child(reset))))
    }

    fn picture(&self, skin: &Skin, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let ui = &skin.manifest.ui;
        let there = ui.background_image.is_some();
        let opacity = ui.background_opacity.unwrap_or(0.12);
        let step = |id: &'static str, symbol: &'static str, by: f32| {
            let to = (opacity + by).clamp(0.02, skins::MOST_OPACITY);
            Button::new(id).small().ghost().icon(icon(symbol)).on_click(cx.listener(move |this, _, window, cx| {
                // without the noise that comes of adding fractions
                let to = (f64::from(to) * 100.0).round() / 100.0;
                this.set(&["ui", "background_opacity"], Some(to.into()), window, cx);
            }))
        };
        let less = step("fainter", "minus", -0.02);
        let more = step("stronger", "plus", 0.02);
        let none = self.undo_one("no-picture".into(), &["ui", "background_image"], cx);
        div()
            .flex()
            .items_center()
            .gap(theme::space(1.))
            .map(|d| {
                if !there {
                    return d;
                }
                d.child(less)
                    .child(div().w(px(38.)).text_center().child(format!("{:.0} %", opacity * 100.0)))
                    .child(more)
                    .child(none)
            })
            .child(Button::new("picture").small().outline().label(tr("Elegir…", "Choose…")).on_click(cx.listener(
                |this, _, window, cx| {
                    let to = |e: &str| ["png", "jpg", "jpeg"].contains(&e).then(|| format!("images/fondo.{e}"));
                    let then = |this: &mut Self, name: String, window: &mut Window, cx: &mut Context<Self>| {
                        this.set(&["ui", "background_image"], Some(name.into()), window, cx);
                    };
                    this.bring(to, then, window, cx);
                },
            )))
    }

    fn icons(&self, skin: &Skin, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let names = ICONS.iter().filter_map(|i| i.0.strip_prefix("icons/")?.strip_suffix(".svg"));
        let all: Vec<Button> = names
            .map(|name| {
                let own = skin.icons().any(|i| i.0 == name);
                let tip =
                    if own { fill(tr("{}: volver al de la app", "{}: back to the app's"), name) } else { name.into() };
                icon_button(SharedString::from(format!("icon-{name}")), name, tip).selected(own).on_click(cx.listener(
                    move |this, _, window, cx| {
                        let file = format!("icons/{name}.svg");
                        if !own {
                            return this.bring(
                                move |e| (e == "svg").then(|| file.clone()),
                                |_, _, _, _| {},
                                window,
                                cx,
                            );
                        }
                        if let Some(folder) = this.skin(cx).and_then(|s| s.folder)
                            && let Err(e) = skins::discard(&folder.join(file))
                        {
                            tell(format!("{e:#}"), window, cx);
                        }
                        skins::reload(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();
        card(cx)
            .p(theme::space(4.))
            .gap(theme::space(3.))
            .child(note(
                tr(
                    "Elige un icono para cambiarlo por un SVG tuyo. Se dibujan de un solo color.",
                    "Choose an icon to change it for an SVG of yours. They're drawn in one colour.",
                ),
                cx,
            ))
            .child(div().flex().flex_wrap().gap(theme::space(1.)).children(all))
    }
}

impl Render for SkinEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(skin) = self.skin(cx) else {
            return div().child(note(tr("Esta skin ya no está.", "This skin is gone."), cx)).into_any_element();
        };
        let m = skin.manifest.clone();
        let ui = &m.ui;
        macro_rules! named {
            ($($value:expr, $es:literal, $en:literal);* $(;)?) => { [$(($value, $es, $en, $value.key())),*] };
        }
        let sides = [(false, tr("Claro", "Light")), (true, tr("Oscuro", "Dark"))];
        let has = [m.theme.light_name.is_some(), m.theme.dark_name.is_some()];
        let sides =
            sides.into_iter().filter(|s| has[usize::from(s.0)] || has == [false, false]).map(|(dark, label)| {
                Button::new(label)
                    .small()
                    .ghost()
                    .label(label)
                    .selected(dark == self.dark)
                    .on_click(cx.listener(move |this, _, window, cx| this.show(dark, window, cx)))
            });
        let sides: Vec<Button> = sides.collect();
        let exported = cx.entity();
        let bar = div()
            .flex()
            .items_center()
            .gap(theme::space(2.))
            .child(
                Button::new("editor-done")
                    .small()
                    .primary()
                    .label(tr("Hecho", "Done"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
            )
            .child(
                Button::new("editor-undo")
                    .small()
                    .outline()
                    .icon(icon("rotate-ccw"))
                    .label(tr("Deshacer", "Undo"))
                    .disabled(self.before.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx))),
            )
            .child(div().flex_1())
            .child(Button::new("editor-file").small().ghost().label("skin.toml").icon(icon("external-link")).on_click(
                cx.listener(|this, _, _, cx| {
                    if let Some((file, _)) = this.text(cx) {
                        cx.open_with_system(&file);
                    }
                }),
            ))
            .child(
                Button::new("editor-export")
                    .small()
                    .ghost()
                    .icon(icon("share"))
                    .label(tr("Exportar", "Export"))
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        let (whole, colours) = (exported.clone(), exported.clone());
                        let menu =
                            choice(menu, tr("La skin entera…", "The whole skin…"), false, move |window, cx| {
                                if let Some(skin) = whole.read(cx).skin(cx) {
                                    export_skin(&skin, window, cx);
                                }
                            });
                        choice(
                            menu,
                            tr("Solo los temas, para otras apps (.json)…", "Just the themes, for other apps (.json)…"),
                            false,
                            move |window, cx| {
                                let Some(skin) = colours.read(cx).skin(cx) else { return };
                                let m = &skin.manifest;
                                let look = theme::look(cx);
                                let named = [(" claro", " Light"), (" oscuro", " Dark")];
                                let own: Vec<_> = look
                                    .themes
                                    .iter()
                                    .zip(named)
                                    .map(|(t, n)| {
                                        let name = format!("{}{}", m.name, tr(n.0, n.1));
                                        let changes = serde_json::Map::from_iter([("name".to_owned(), name.into())]);
                                        t.clone().with(&changes)
                                    })
                                    .collect();
                                let text = themes::write(&m.name, m.author.as_deref(), &own.iter().collect::<Vec<_>>());
                                save_as(format!("{}.json", m.name), text.into_bytes(), window, cx);
                            },
                        )
                    }),
            );
        let custom = &skin.custom[usize::from(self.dark)];
        let size = custom.get("font.size").and_then(|v| v.as_f64()).unwrap_or(f64::from(cx.theme().font_size));
        let radius = custom.get("radius").and_then(|v| v.as_f64()).unwrap_or(f64::from(cx.theme().radius));
        let interface = custom.get("font.family").and_then(|v| v.as_str()).map(Into::into);
        let warnings = skin.warnings.iter().map(|w| note(w.shown(), cx).text_color(theme::palette(cx).red_text));
        let warnings: Vec<Div> = warnings.collect();
        let rows = |rows: Vec<Div>, cx: &App| card(cx).px(theme::space(4.)).py(theme::space(2.)).children(rows);
        let about = vec![
            self.line(tr("Nombre", "Name"), div().w(px(220.)).child(Input::new(&self.name).small())),
            self.line(tr("Autor", "Author"), div().w(px(220.)).child(Input::new(&self.author).small())),
            self.line(
                tr("Tema claro de partida", "Light theme to start from"),
                self.start_from(false, m.theme.light_name.clone(), cx),
            ),
            self.line(
                tr("Tema oscuro de partida", "Dark theme to start from"),
                self.start_from(true, m.theme.dark_name.clone(), cx),
            ),
        ];
        let family = m.transcript.font_family.clone();
        let shape = vec![
            self.line(tr("Letra de la app", "The app's type"), self.font("app-font", interface, &["theme", "custom", "font.family"], cx)),
            self.line(tr("Letra de la transcripción", "The transcript's type"), self.font("words-font", family, &["transcript", "font_family"], cx)),
            self.line(tr("Tamaño de la app", "Size of the app's type"), self.number("font.size", size, 1.0, cx)),
            self.line(tr("Esquinas", "Corners"), self.number("radius", radius, 2.0, cx)),
            self.line(tr("Espacio", "Spacing"), {
                let all = named![Density::Comfortable, "Normal", "Normal"; Density::Compact, "Compacto", "Compact"; Density::Spacious, "Amplio", "Spacious"];
                self.options("density", ui.density, &all, cx)
            }),
        ];
        let layout = vec![
            self.line(tr("Barra lateral", "Sidebar"), {
                let all = named![Side::Left, "Izquierda", "Left"; Side::Right, "Derecha", "Right"];
                self.options("sidebar_position", ui.sidebar_position, &all, cx)
            }),
            self.line(tr("Reproductor", "Player"), {
                let all = named![Place::Bottom, "Abajo", "Bottom"; Place::Top, "Arriba", "Top"];
                self.options("player_position", ui.player_position, &all, cx)
            }),
            self.line(tr("Inicio", "Start screen"), {
                let all = named![Home::Cards, "Tarjetas", "Cards"; Home::List, "Lista", "List"];
                self.options("home", ui.home, &all, cx)
            }),
            self.line(tr("Onda", "Wave"), {
                let all = named![Wave::Bars, "Barras", "Bars"; Wave::Line, "Línea", "Line"; Wave::Solid, "Sólida", "Solid"];
                self.options("wave", ui.wave, &all, cx)
            }),
            self.line(tr("Nombre de quien habla", "Speaker's name"), {
                let all = named![Label::Name, "Solo el nombre", "Just the name"; Label::Pill, "Etiqueta", "Label"; Label::Bar, "Barra", "Bar"];
                self.options("speaker_label", ui.speaker_label, &all, cx)
            }),
            self.line(tr("Imagen de fondo", "Background picture"), self.picture(&skin, cx)),
        ];
        div()
            .flex()
            .flex_col()
            .gap(theme::space(4.))
            .child(bar)
            .children(warnings)
            .child(rows(about, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading(tr("COLORES", "COLOURS"), cx))
                    .child(div().flex().gap(theme::space(1.)).children(sides)),
            )
            .child(self.colours(&skin, cx))
            .child(heading(tr("LETRA Y FORMA", "TYPE AND SHAPE"), cx))
            .child(rows(shape, cx))
            .child(heading(tr("DISPOSICIÓN", "LAYOUT"), cx))
            .child(rows(layout, cx))
            .child(heading(tr("ICONOS", "ICONS"), cx))
            .child(self.icons(&skin, cx))
            .into_any_element()
    }
}
