//! Settings › Appearance: choosing themes and skins, and taking them in and out of the app.
use crate::i18n::{fill, tr};
use crate::settings::{self, Appearance};
use crate::skins::{self, Added, Address, Incoming, Place, Side, Skin, Ui, library};
use crate::themes::{self, Problem, Theme};
use crate::ui::home::choice;
use crate::ui::skin_editor::SkinEditor;
use crate::ui::theme::{self, card, heading, icon, note};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme, Disableable, Selectable, Sizable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Where people leave theirs: there's no catalogue of ours.
const OTHERS: &str = "https://github.com/topics/transcriber-skin";
/// How many themes are drawn at once: the rest are found by searching.
const SHOWN: usize = 60;

pub struct AppearancePage {
    search: Entity<InputState>,
    address: Entity<InputState>,
    /// The address is being asked for.
    linking: bool,
    fetching: bool,
    /// The themes listed are the dark ones.
    dark: bool,
    editor: Option<Entity<SkinEditor>>,
}

/// The colours and the layout, in small.
fn miniature(theme: &Theme, ui: &Ui) -> Div {
    let usual = if theme.dark { rgb(0x202020) } else { rgb(0xffffff) };
    let back = theme.colour("background").unwrap_or(usual.into());
    let text = theme.colour("foreground").unwrap_or(gpui_kit::black());
    let get = |key: &str, or: Hsla| theme.colour(key).unwrap_or(or);
    let faint = get("muted.foreground", text.opacity(0.6));
    let line = |width: f32, colour: Hsla| div().h(px(3.)).w(relative(width)).rounded_full().bg(colour);
    let wave = [0.4, 0.9, 0.6, 1.0, 0.5, 0.8, 0.3, 0.7, 0.9, 0.4];
    let player = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .h(px(10.))
        .children(wave.map(|h| div().w(px(2.)).h(px(10. * h)).bg(get("primary.background", text))));
    let above = ui.player_position == Place::Top;
    let side = div().w(px(38.)).flex_none().h_full().p(px(6.)).flex().flex_col().gap(px(4.));
    let side = side
        .bg(crate::ui::colour::over(get("muted.background", back), back))
        .child(line(1.0, faint))
        .child(line(0.7, faint))
        .child(line(0.85, faint));
    let words = div().flex_1().flex().flex_col().justify_center().gap(px(4.)).children([
        line(0.3, get("base.blue", text)),
        line(0.9, text),
        line(0.7, text),
        line(0.25, get("base.green", text)),
        line(0.8, text),
    ]);
    let middle = div()
        .flex_1()
        .h_full()
        .px(px(8.))
        .py(px(6.))
        .flex()
        .flex_col()
        .map(|d| if above { d.child(player).child(words) } else { d.child(words).child(player) });
    let right = ui.sidebar_position == Side::Right;
    div()
        .h(px(72.))
        .w_full()
        .flex()
        .overflow_hidden()
        .bg(back)
        .map(|d| if right { d.child(middle).child(side) } else { d.child(side).child(middle) })
}

/// A skin or theme that can be chosen.
fn tile(id: ElementId, chosen: bool, preview: Div, name: &str, about: Option<String>, cx: &App) -> Stateful<Div> {
    let p = theme::palette(cx);
    div()
        .id(id)
        .w(px(178.))
        .flex_none()
        .flex()
        .flex_col()
        .rounded(theme::corner(8.))
        .overflow_hidden()
        .cursor_pointer()
        // the width is the same either way, so that nothing moves
        .border_2()
        .border_color(if chosen { p.accent_text } else { cx.theme().border })
        .child(preview)
        .child(
            div()
                .px(px(10.))
                .py(px(6.))
                .h(px(if about.is_some() { 48. } else { 32. }))
                .flex()
                .flex_col()
                .justify_center()
                .border_t_1()
                .border_color(cx.theme().border)
                .child(div().truncate().text_size(theme::type_size(theme::DETAIL)).child(name.to_owned()))
                .children(about.map(|a| note(a, cx).truncate())),
        )
}

/// Says what went wrong, or well.
pub fn tell(text: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::new().message(text.into()), cx);
}

/// Shows what is about to be added, and adds it if that's what the user wants.
pub fn offer(found: anyhow::Result<Incoming>, window: &mut Window, cx: &mut App) {
    let incoming = match found {
        Ok(incoming) => incoming,
        Err(e) => return tell(format!("{e:#}"), window, cx),
    };
    let have = library(cx);
    let (taken, ours) = (incoming.in_the_way(have), incoming.is_built_in(have));
    let dark = theme::look(cx).dark;
    let (name, by, previews, warnings) = match &incoming {
        Incoming::Skin(s) => {
            let part = &s.manifest.theme;
            let names = if dark { [&part.dark_name, &part.light_name] } else { [&part.light_name, &part.dark_name] };
            let shown = names.into_iter().flatten().find_map(|n| have.theme(n, Some(s)));
            let shown = shown.unwrap_or(themes::base(dark)).clone().with(&s.custom[usize::from(dark)]);
            let about = [&s.manifest.author, &s.manifest.description].into_iter().flatten().cloned();
            (
                s.manifest.name.clone(),
                about.collect::<Vec<_>>().join(" · "),
                vec![(shown, s.manifest.ui.clone())],
                s.warnings.iter().map(Problem::shown).collect::<Vec<_>>(),
            )
        }
        Incoming::Themes(_, _, all) => (
            all.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", "),
            all[0].author.clone().unwrap_or_default(),
            all.iter().take(2).map(|t| (t.clone(), Ui::default())).collect(),
            vec![],
        ),
    };
    let incoming = Rc::new(std::cell::Cell::new(Some(incoming)));
    window.open_dialog(cx, move |dialog, _, cx| {
        let add = |id: &'static str, label: &'static str, replace: bool| {
            let incoming = incoming.clone();
            Button::new(id).label(label).on_click(move |_, window, cx| {
                window.close_dialog(cx);
                if let Some(incoming) = incoming.take() {
                    added(incoming.keep(replace, library(cx)), window, cx);
                }
            })
        };
        let previews = previews.iter().map(|(t, ui)| {
            let frame = div().w(px(190.)).rounded(theme::corner(8.)).overflow_hidden().border_1();
            frame.border_color(cx.theme().border).child(miniature(t, ui))
        });
        let footer = DialogFooter::new().child(
            Button::new("add-none").ghost().label(tr("Cancelar", "Cancel")).on_click(|_, window, cx| {
                window.close_dialog(cx);
            }),
        );
        let footer = match (taken, ours) {
            (false, _) => footer.child(add("add", tr("Añadir", "Add"), false).primary()),
            (true, true) => footer.child(add("add-copy", tr("Guardar una copia", "Keep a copy"), false).primary()),
            (true, false) => footer
                .child(add("add-copy", tr("Guardar las dos", "Keep both"), false).outline())
                .child(add("add-instead", tr("Reemplazar", "Replace"), true).primary()),
        };
        dialog
            .title(fill(tr("¿Añadir «{}»?", "Add “{}”?"), &name))
            .w(px(460.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::space(3.))
                    .child(div().flex().gap(theme::space(3.)).children(previews))
                    .when(!by.is_empty(), |d| d.child(note(by.clone(), cx)))
                    .when(taken, |d| d.child(tr("Ya tienes una con ese nombre.", "You already have one by that name.")))
                    .children(warnings.iter().map(|w| note(w.clone(), cx))),
            )
            .footer(footer)
    });
}

fn added(result: anyhow::Result<Added>, window: &mut Window, cx: &mut App) {
    match result {
        Ok(Added::Skin(id)) => {
            skins::reload(cx);
            choose_skin(Some(id), cx);
        }
        Ok(Added::Themes(all)) => {
            skins::reload(cx);
            theme::choose(cx, |s| {
                for t in &all {
                    let chosen = if t.dark { &mut s.dark_theme } else { &mut s.light_theme };
                    *chosen = Some(t.name.clone());
                }
            });
        }
        Err(e) => tell(format!("{e:#}"), window, cx),
    }
}

/// Uses a skin, with the themes it comes with.
pub fn choose_skin(id: Option<String>, cx: &mut App) {
    theme::choose(cx, |s| (s.skin, s.light_theme, s.dark_theme) = (id, None, None));
}

/// Asks where to leave a file, and writes it.
pub fn save_as(name: String, contents: Vec<u8>, window: &mut Window, cx: &mut App) {
    let folder = std::env::home_dir().unwrap_or_default().join("Documents");
    let chosen = cx.prompt_for_new_path(&folder, Some(&name.replace(['/', ':'], "-")));
    window
        .spawn(cx, async move |cx| {
            if let Ok(Ok(Some(path))) = chosen.await
                && let Err(e) = std::fs::write(&path, contents)
            {
                let _ = cx.update(|window, cx| tell(format!("{}: {e}", path.display()), window, cx));
            }
        })
        .detach();
}

pub fn export_skin(skin: &Skin, window: &mut Window, cx: &mut App) {
    match skins::pack(skin) {
        Ok(bytes) => save_as(format!("{}.transcriberskin", skin.manifest.name), bytes, window, cx),
        Err(e) => tell(format!("{e:#}"), window, cx),
    }
}

impl AppearancePage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Buscar un tema", "Search for a theme")));
        let hint = tr("usuario/repositorio, o https://…", "user/repository, or https://…");
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&address, window, |this, _, e: &InputEvent, window, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                this.ask_to_fetch(window, cx);
            }
        })
        .detach();
        let dark = theme::look(cx).dark;
        Self { search, address, linking: false, fetching: false, dark, editor: None }
    }

    pub fn edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if settings::get(cx).skin.as_deref() != Some(id) || theme::is_plain() {
            choose_skin(Some(id.into()), cx);
        }
        let editor = cx.new(|cx| SkinEditor::new(id.into(), window, cx));
        cx.subscribe(&editor, |this, _, _: &DismissEvent, cx| this.stop_editing(cx)).detach();
        self.editor = Some(editor);
        cx.notify();
    }

    /// Back to the gallery, and to the appearance that was being used.
    pub fn stop_editing(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor.take() {
            editor.update(cx, |e, cx| e.finish(cx));
            theme::preview(None, cx);
            cx.notify();
        }
    }

    /// A skin of the user's, made from one or from the themes in use.
    fn create(&mut self, from: Option<&Skin>, window: &mut Window, cx: &mut Context<Self>) {
        let names = theme::look(cx).themes.each_ref().map(|t| t.name.clone());
        match skins::create(library(cx), from, [&names[0], &names[1]]) {
            Ok(id) => {
                skins::reload(cx);
                self.edit(&id, window, cx);
            }
            Err(e) => tell(format!("{e:#}"), window, cx),
        }
    }

    fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: true, directories: true, multiple: false, prompt: None };
        let chosen = cx.prompt_for_paths(options);
        window
            .spawn(cx, async move |cx| {
                if let Ok(Ok(Some(paths))) = chosen.await
                    && let Some(path) = paths.first()
                {
                    let _ = cx.update(|window, cx| offer(Incoming::open(path), window, cx));
                }
            })
            .detach();
    }

    /// Says where it would be downloaded from, and waits for a yes.
    fn ask_to_fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fetching {
            return;
        }
        let address = match Address::read(&self.address.read(cx).value()) {
            Ok(address) => Rc::new(address),
            Err(e) => return tell(format!("{e:#}"), window, cx),
        };
        let page = cx.entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let (page, go) = (page.clone(), address.clone());
            dialog
                .title(fill(tr("¿Descargar de {}?", "Download from {}?"), &address.site))
                .w(px(440.))
                .child(note(
                    tr(
                        "Verás cómo es antes de añadirla. Las skins son de quien las publica: no las hemos revisado, pero solo pueden cambiar el aspecto.",
                        "You'll see what it's like before adding it. Skins are their author's: we haven't reviewed them, but all they can change is the look.",
                    ),
                    cx,
                ))
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("fetch-no")
                                .ghost()
                                .label(tr("Cancelar", "Cancel"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(Button::new("fetch-yes").primary().label(tr("Descargar", "Download")).on_click(
                            move |_, window, cx| {
                                window.close_dialog(cx);
                                page.update(cx, |this, cx| this.fetch(go.clone(), window, cx));
                            },
                        )),
                )
        });
    }

    fn fetch(&mut self, address: Rc<Address>, window: &mut Window, cx: &mut Context<Self>) {
        self.fetching = true;
        let address = Address::clone(&address);
        let work = cx.background_spawn(async move { address.fetch() });
        cx.spawn_in(window, async move |this, cx| {
            let found = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.fetching = false;
                if found.is_ok() {
                    this.linking = false;
                    this.address.update(cx, |a, cx| a.set_value("", window, cx));
                }
                offer(found, window, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn discard(&mut self, path: &Path, names: &[String], window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = skins::discard(path) {
            return tell(format!("{e:#}"), window, cx);
        }
        skins::reload(cx);
        theme::choose(cx, |s| {
            for chosen in [&mut s.skin, &mut s.light_theme, &mut s.dark_theme] {
                chosen.take_if(|c| names.contains(c));
            }
        });
        tell(tr("Está en la Papelera", "It's in the Trash"), window, cx);
    }

    fn skin_tile(&self, skin: &Skin, cx: &mut Context<Self>) -> AnyElement {
        let have = library(cx);
        let chosen = theme::skin(have, settings::get(cx)).is_some_and(|s| s.id() == skin.id());
        let look = theme::look(cx);
        let part = &skin.manifest.theme;
        let names = if look.dark { [&part.dark_name, &part.light_name] } else { [&part.light_name, &part.dark_name] };
        let found = names.into_iter().flatten().find_map(|n| have.theme(n, Some(skin)));
        let shown = found.unwrap_or(themes::base(look.dark));
        let shown = shown.clone().with(&skin.custom[usize::from(shown.dark)]);
        let about = skin.manifest.author.clone().unwrap_or_else(|| tr("Tuya", "Yours").into());
        let id = skin.id().to_owned();
        let pick = id.clone();
        let (page, mine, name) = (cx.entity(), skin.folder.clone(), skin.manifest.name.clone());
        let more = Button::new(SharedString::from(format!("more-{id}")))
            .small()
            .ghost()
            .icon(icon("settings"))
            .tooltip(tr("Opciones", "Options"))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let with = |f: fn(&mut Self, &Skin, &mut Window, &mut Context<Self>)| {
                    let (page, id) = (page.clone(), id.clone());
                    move |window: &mut Window, cx: &mut App| {
                        let Some(skin) = library(cx).skin(&id).cloned() else { return };
                        page.update(cx, |this, cx| f(this, &skin, window, cx));
                    }
                };
                let menu = menu.when(mine.is_some(), |menu| {
                    let edit = with(|this, skin, window, cx| this.edit(skin.id(), window, cx));
                    choice(menu, tr("Editar", "Edit"), false, edit)
                });
                let copy = with(|this, skin, window, cx| this.create(Some(skin), window, cx));
                let menu = choice(menu, tr("Duplicar y editar", "Duplicate and edit"), false, copy);
                let export = with(|_, skin, window, cx| export_skin(skin, window, cx));
                let menu = choice(menu, tr("Exportar…", "Export…"), false, export);
                let Some(folder) = mine.clone() else { return menu };
                let show = choice(menu, tr("Mostrar en el Finder", "Show in Finder"), false, move |_, cx| {
                    cx.reveal_path(&folder);
                });
                let discard = with(|this, skin, window, cx| {
                    let (Some(folder), names) = (skin.folder.clone(), [skin.id().to_owned()]) else { return };
                    this.discard(&folder, &names, window, cx);
                });
                choice(show.separator(), tr("Borrar", "Delete"), false, discard)
            });
        let tile_id = ElementId::from(SharedString::from(format!("skin-{pick}")));
        tile(tile_id, chosen, miniature(&shown, &skin.manifest.ui), &name, Some(about), cx)
            .test_support()
            .relative()
            .child(div().absolute().bottom(px(8.)).right(px(4.)).bg(cx.theme().background).child(more))
            .on_click(move |_, _, cx| choose_skin(Some(pick.clone()), cx))
            .into_any_element()
    }

    fn gallery(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let s = settings::get(cx).clone();
        let looks = [
            (Appearance::System, tr("Sistema", "System")),
            (Appearance::Light, tr("Claro", "Light")),
            (Appearance::Dark, tr("Oscuro", "Dark")),
        ];
        let looks = looks.map(|(a, label)| {
            let button = Button::new(label).small().ghost().label(label).selected(a == s.appearance);
            button.on_click(move |_, window, cx| {
                settings::change(cx, |s| s.appearance = a);
                theme::apply(Some(window), cx);
            })
        });
        let skin = theme::skin(library(cx), &s).cloned();
        let only = skin.as_ref().and_then(|s| {
            let part = &s.manifest.theme;
            match (&part.light_name, &part.dark_name) {
                (Some(_), None) => Some(tr("Esta skin es solo clara.", "This skin is only light.")),
                (None, Some(_)) => Some(tr("Esta skin es solo oscura.", "This skin is only dark.")),
                _ => None,
            }
        });
        let mode = card(cx).child(
            div()
                .flex()
                .items_center()
                .gap(theme::space(3.))
                .px(theme::space(4.))
                .h(theme::row(48.))
                .child(div().flex_1().child(tr("Modo", "Mode")))
                .children(only.map(|o| note(o, cx)))
                .child(div().flex().gap(theme::space(1.)).children(looks)),
        );

        let problems: Vec<String> =
            library(cx).problems.iter().chain(&theme::look(cx).remarks).map(Problem::shown).collect();
        let problems = (!problems.is_empty()).then(|| {
            card(cx).p(theme::space(4.)).gap(theme::space(2.)).children(problems.into_iter().take(12).map(|p| {
                div()
                    .flex()
                    .gap(theme::space(2.))
                    .child(icon("triangle-alert").small().flex_none().text_color(theme::palette(cx).red_text))
                    .child(div().flex_1().min_w_0().text_size(theme::type_size(theme::DETAIL)).child(p))
            }))
        });

        let base = themes::base(theme::look(cx).dark);
        let original = tile(
            "skin-original".into(),
            skin.is_none(),
            miniature(base, &Ui::default()),
            tr("Original", "Original"),
            Some("Transcriber".into()),
            cx,
        )
        .test_support()
        .on_click(|_, _, cx| theme::choose_base(cx));
        let all: Vec<Skin> = library(cx).skins.clone();
        let tiles: Vec<AnyElement> = all.iter().map(|s| self.skin_tile(s, cx)).collect();
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap(theme::space(2.))
            .child(Button::new("new-skin").small().primary().icon(icon("plus")).label(tr("Nueva", "New")).on_click(
                cx.listener(|this, _, window, cx| {
                    let from = theme::skin(library(cx), settings::get(cx)).cloned();
                    this.create(from.as_ref(), window, cx);
                }),
            ))
            .child(
                Button::new("import-skin")
                    .small()
                    .outline()
                    .label(tr("Importar…", "Import…"))
                    .on_click(cx.listener(|this, _, window, cx| this.import(window, cx))),
            )
            .child(
                Button::new("link-skin")
                    .small()
                    .outline()
                    .selected(self.linking)
                    .label(tr("Desde un enlace…", "From a link…"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.linking = !this.linking;
                        if this.linking {
                            this.address.focus_handle(cx).focus(window, cx);
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new("skins-folder").small().ghost().label(tr("Abrir la carpeta", "Open the folder")).on_click(
                    |_, _, cx| {
                        let _ = std::fs::create_dir_all(skins::skins_folder());
                        cx.open_with_system(&skins::skins_folder());
                    },
                ),
            )
            .child(
                Button::new("others")
                    .small()
                    .ghost()
                    .icon(icon("external-link"))
                    .label(tr("Ver las de otros", "See other people's"))
                    .on_click(|_, _, cx| cx.open_url(OTHERS)),
            );
        let link = self.linking.then(|| {
            div()
                .flex()
                .gap(theme::space(2.))
                .child(div().flex_1().child(Input::new(&self.address).small().prefix(icon("link").small())))
                .child(
                    Button::new("fetch")
                        .small()
                        .outline()
                        .disabled(self.fetching)
                        .label(if self.fetching {
                            tr("Descargando…", "Downloading…")
                        } else {
                            tr("Descargar", "Download")
                        })
                        .on_click(cx.listener(|this, _, window, cx| this.ask_to_fetch(window, cx))),
                )
        });

        div()
            .flex()
            .flex_col()
            .gap(theme::space(4.))
            .child(mode)
            .when(theme::is_plain(), |d| {
                d.child(note(
                    tr(
                        "Has abierto la app con ⌥: se ve con el estilo original hasta que elijas otro.",
                        "You opened the app with ⌥: it has its original look until you choose another.",
                    ),
                    cx,
                ))
            })
            .children(problems)
            .child(heading("SKINS", cx))
            .child(buttons)
            .children(link)
            .child(div().flex().flex_wrap().gap(theme::space(3.)).child(original).children(tiles))
            .child(self.themes(cx))
    }

    fn themes(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let wanted = self.search.read(cx).value().to_lowercase();
        let used = theme::look(cx).themes[usize::from(self.dark)].name.clone();
        let library = library(cx);
        let mut all: Vec<&Theme> = library.themes.iter().rev().collect();
        all.extend(themes::built_in());
        let mut seen = std::collections::HashSet::new();
        all.retain(|t| t.dark == self.dark && t.name.to_lowercase().contains(&wanted) && seen.insert(t.name.clone()));
        let more = all.len().saturating_sub(SHOWN);
        let tiles: Vec<AnyElement> = all
            .into_iter()
            .take(SHOWN)
            .map(|t| {
                let (name, dark, path) = (t.name.clone(), t.dark, t.path.clone());
                let id = ElementId::from(SharedString::from(format!("theme-{name}")));
                let pick = name.clone();
                let tile = tile(id, name == used, miniature(t, &Ui::default()), &name, None, cx);
                let discard = path.map(|path: PathBuf| {
                    let names: Vec<String> = library
                        .themes
                        .iter()
                        .filter(|t| t.path.as_ref() == Some(&path))
                        .map(|t| t.name.clone())
                        .collect();
                    let tip = tr("Borrar el archivo de este tema", "Delete this theme's file");
                    let button = theme::icon_button(SharedString::from(format!("drop-{name}")), "trash", tip);
                    let button = button.on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.discard(&path, &names, window, cx);
                    }));
                    div().absolute().bottom(px(1.)).right(px(2.)).bg(cx.theme().background).child(button)
                });
                tile.test_support()
                    .relative()
                    .children(discard)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        theme::choose(cx, |s| {
                            *(if dark { &mut s.dark_theme } else { &mut s.light_theme }) = Some(pick.clone());
                        });
                    }))
                    .into_any_element()
            })
            .collect();
        let none = tiles.is_empty();
        let sides =
            [(false, tr("Para el modo claro", "For light mode")), (true, tr("Para el modo oscuro", "For dark mode"))];
        let sides = sides.map(|(dark, label)| {
            Button::new(label).small().ghost().label(label).selected(dark == self.dark).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.dark = dark;
                    cx.notify();
                },
            ))
        });
        div()
            .flex()
            .flex_col()
            .gap(theme::space(3.))
            .pt(theme::space(2.))
            .child(heading(tr("TEMAS", "THEMES"), cx))
            .child(note(
                tr(
                    "Solo cambian colores y letra. Sirven los de gpui-kit (.json) y los Base16 y Base24 (.yaml): arrástralos a la ventana.",
                    "They only change colours and type. gpui-kit's (.json) will do, and so will Base16 and Base24 (.yaml): drop them on the window.",
                ),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::space(1.))
                    .children(sides)
                    .child(div().flex_1())
                    .child(div().w(px(200.)).child(Input::new(&self.search).small().prefix(icon("search").small()))),
            )
            .child(div().flex().flex_wrap().gap(theme::space(3.)).children(tiles))
            .when(none, |d| d.child(note(tr("No hay ninguno con ese nombre.", "There's none by that name."), cx)))
            .when(more > 0, |d| {
                d.child(note(fill(tr("Y {} más: búscalos por su nombre.", "And {} more: search for them by name."), more), cx))
            })
    }
}

impl Render for AppearancePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.editor {
            Some(editor) => editor.clone().into_any_element(),
            None => self.gallery(cx).into_any_element(),
        }
    }
}
