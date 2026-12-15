//! The library: every transcript, by date, with what is under way on top.
use crate::hub::{Job, hub};
use crate::i18n::{fill, keys, size, tr};
use crate::settings;
use crate::transcript::clock;
use crate::ui::theme::{self, BAR, heading, icon, icon_button};
use crate::when;
use crate::workspace::Workspace;
use crate::{NewTranscript, OpenSettings, ToggleSidebar};
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{ActiveTheme, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use transcriber_engine::history::{Entry, Kind};
use transcriber_engine::recogniser::Device;

pub fn kind_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Microphone => "mic",
        Kind::App => "app-window",
        Kind::Tab => "globe",
        Kind::File => "audio-lines",
        Kind::Podcast => "headphones",
    }
}

#[derive(Clone, PartialEq)]
pub enum Row {
    Group(String),
    Entry(usize),
}

impl Workspace {
    /// The library as rows: a heading for each stretch of time, then its transcripts.
    pub fn rows(&self) -> Vec<Row> {
        let now = when::now();
        let mut last = None;
        let mut out = vec![];
        for (i, e) in self.entries.iter().enumerate() {
            let group = when::group(e.created_at, now);
            if last.as_ref() != Some(&group) {
                out.push(Row::Group(group.clone()));
                last = Some(group);
            }
            out.push(Row::Entry(i));
        }
        out
    }

    pub fn start_renaming(&mut self, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(entry.name.clone()));
        input.focus_handle(cx).focus(window, cx);
        cx.subscribe_in(&input, window, |this, input, e: &InputEvent, window, cx| {
            if matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur)
                && let Some((id, _)) = this.renaming.take()
            {
                let name = input.read(cx).value();
                this.rename(&id, &name, cx);
                if matches!(e, InputEvent::PressEnter { .. }) {
                    this.focus.focus(window, cx);
                }
                cx.notify();
            }
        })
        .detach();
        self.renaming = Some((entry.id.clone(), input));
        cx.notify();
    }

    pub fn sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mirrored = theme::is_mirrored(cx);
        let rows = self.rows();
        let app = cx.entity();
        let searching = !self.search.read(cx).value().trim().is_empty();
        let list = list(self.list.clone(), move |i, _, cx| match rows.get(i) {
            Some(Row::Group(name)) => heading(name.clone(), cx)
                .px(theme::space(4.))
                .pt(theme::space(4.))
                .pb(theme::space(1.))
                .into_any_element(),
            Some(Row::Entry(i)) => entry_row(&app, *i, cx),
            None => div().into_any_element(),
        });
        let running: Vec<AnyElement> = self
            .running
            .iter()
            .enumerate()
            .map(|(i, document)| {
                let d = document.read(cx);
                let t = d.shared.read();
                let (live, name, chosen) = (d.is_live(), d.entry.name.clone(), self.current.as_ref() == Some(document));
                let state = match t.progress {
                    Some(p) => format!("{:.0} %", p * 100.),
                    None => clock(t.loudness.duration()),
                };
                drop(t);
                let document = document.clone();
                row(("running", i).into(), chosen, cx)
                    .child(if live {
                        div().size(px(8.)).m(px(4.)).rounded_full().bg(cx.theme().danger).into_any_element()
                    } else {
                        icon("loader-circle").small().text_color(cx.theme().muted_foreground).into_any_element()
                    })
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .text_size(theme::type_size(theme::SMALL))
                            .text_color(cx.theme().muted_foreground)
                            .child(state),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.show(Some(document.clone()), window, cx)))
                    .into_any_element()
            })
            .collect();
        let nothing = self.entries.is_empty().then(|| {
            theme::note(
                if searching {
                    tr("Nada coincide con la búsqueda.", "Nothing matches the search.")
                } else {
                    tr("Tus transcripciones aparecerán aquí.", "Your transcripts will appear here.")
                },
                cx,
            )
            .px(theme::space(4.))
            .pt(theme::space(4.))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                theme::drag_area("sidebar-bar")
                    .h(px(BAR))
                    .flex_none()
                    .flex()
                    .items_center()
                    .when(!mirrored, |d| d.justify_end())
                    .px(theme::space(3.))
                    .child(
                        theme::controls().child(
                            icon_button(
                                "hide-sidebar",
                                theme::panel_icon(mirrored),
                                tr("Ocultar la barra lateral  ⌥⌘S", "Hide the sidebar  ⌥⌘S"),
                            )
                            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx)),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::space(2.))
                    .px(theme::space(3.))
                    .pb(theme::space(2.))
                    .child(
                        Button::new("new")
                            .outline()
                            .icon(icon("plus"))
                            .label(tr("Nueva transcripción", "New transcript"))
                            .tooltip(keys("⌘N"))
                            .on_click(|_, window, cx| window.dispatch_action(Box::new(NewTranscript), cx)),
                    )
                    .child(Input::new(&self.search).small().prefix(icon("search").small()).cleanable(true)),
            )
            .when(!running.is_empty(), |d| {
                d.child(
                    heading(tr("En curso", "Under way"), cx)
                        .px(theme::space(4.))
                        .pt(theme::space(2.))
                        .pb(theme::space(1.)),
                )
                .children(running)
            })
            .children(nothing)
            .child(list.flex_1().min_h_0())
            .children(self.working(cx))
            .child(self.footer(cx))
    }

    /// A download or another job under way.
    fn working(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(f) = &self.fetch {
            return Some(f.progress(cx));
        }
        let hub = hub(cx);
        let hub = hub.read(cx);
        if let Some(job) = &hub.job {
            return Some(job_progress(job, cx));
        }
        let error = self.error.clone().or_else(|| hub.error.clone().map(Into::into))?;
        Some(
            div()
                .flex()
                .items_start()
                .gap(theme::space(1.))
                .px(theme::space(4.))
                .py(theme::space(2.))
                .border_t_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(theme::type_size(theme::NOTE))
                        .text_color(theme::palette(cx).red_text)
                        .child(error),
                )
                .child(icon_button("dismiss", "x", tr("Cerrar", "Dismiss")).xsmall().on_click(cx.listener(
                    |this, _, _, cx| {
                        this.error = None;
                        crate::hub::hub(cx).update(cx, |hub, _| hub.error = None);
                        cx.notify();
                    },
                )))
                .into_any_element(),
        )
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let s = settings::get(cx);
        let device = if s.device == Device::Gpu { "GPU" } else { "CPU" };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(theme::space(1.))
            .px(theme::space(3.))
            .py(theme::space(2.))
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .id("model-in-use")
                    .flex_1()
                    .min_w_0()
                    .px(theme::space(1.))
                    .cursor_pointer()
                    .text_size(theme::type_size(theme::NOTE))
                    .text_color(cx.theme().muted_foreground)
                    .child(div().truncate().child(format!("{} · {device}", s.model().name)))
                    .on_click(|_, _, cx| crate::ui::settings::open(crate::ui::settings::Page::Models, cx)),
            )
            .child(
                icon_button("settings", "settings", tr("Ajustes  ⌘,", "Settings  ⌘,"))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
            )
    }
}

pub fn job_progress(job: &Job, cx: &App) -> AnyElement {
    let own = job.clone();
    progress(&job.name, job.done(), job.total(), move || own.cancel(), cx)
}

/// Something slow under way, with its bar and a way out.
pub fn progress(name: &str, done: u64, total: u64, cancel: impl Fn() + 'static, cx: &App) -> AnyElement {
    let part = if total > 0 { done as f32 / total as f32 * 100. } else { 0. };
    div()
        .flex()
        .flex_col()
        .gap(theme::space(1.))
        .px(theme::space(4.))
        .py(theme::space(2.))
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme::space(1.))
                .text_size(theme::type_size(theme::NOTE))
                .child(div().flex_1().min_w_0().truncate().child(name.to_owned()))
                .child(
                    icon_button("cancel-job", "x", tr("Cancelar", "Cancel")).xsmall().on_click(move |_, _, _| cancel()),
                ),
        )
        .child(Progress::new("job").value(part).h(px(4.)))
        .child(theme::note(
            if total > 0 { fill(&fill(tr("{} de {}", "{} of {}"), size(done)), size(total)) } else { size(done) },
            cx,
        ))
        .into_any_element()
}

fn row(id: ElementId, chosen: bool, cx: &App) -> Stateful<Div> {
    let p = theme::palette(cx);
    let (selected, hover) = (p.selected, p.hover);
    div()
        .id(id)
        .mx(theme::space(2.))
        .px(theme::space(2.))
        .h(theme::row(32.))
        .flex()
        .items_center()
        .gap(theme::space(2.))
        .rounded(theme::corner(6.))
        .cursor_pointer()
        .map(|d| if chosen { d.bg(selected) } else { d.hover(move |s| s.bg(hover)) })
}

fn entry_row(app: &Entity<Workspace>, index: usize, cx: &mut App) -> AnyElement {
    let this = app.read(cx);
    let Some(entry) = this.entries.get(index).cloned() else { return div().into_any_element() };
    let chosen = this.current.as_ref().is_some_and(|d| d.read(cx).entry.id == entry.id);
    if let Some((_, input)) = this.renaming.as_ref().filter(|r| r.0 == entry.id) {
        return div().px(theme::space(2.)).child(Input::new(input).small()).into_any_element();
    }
    let faint = cx.theme().muted_foreground;
    let (open, menu_app, menu_entry) = (app.clone(), app.clone(), entry.clone());
    let unfinished = (!entry.complete).then(|| theme::badge(tr("sin terminar", "unfinished"), cx));
    let line = row(("entry", index).into(), chosen, cx)
        .test_support()
        .child(icon(kind_icon(entry.kind)).small().text_color(faint))
        .child(div().flex_1().min_w_0().truncate().child(entry.name.clone()))
        .children(unfinished)
        .child(
            div().flex_none().text_size(theme::type_size(theme::SMALL)).text_color(faint).child(clock(entry.duration)),
        )
        .on_click(move |_, window, cx| open.update(cx, |this, cx| this.open_entry(entry.clone(), window, cx)))
        .context_menu(move |menu, _, _| {
            let (a, e) = (menu_app.clone(), menu_entry.clone());
            let rename = PopupMenuItem::new(tr("Cambiar el nombre…", "Rename…")).on_click(move |_, window, cx| {
                let e = e.clone();
                // once the menu has gone, or it would take the focus back
                let a = a.clone();
                window.defer(cx, move |window, cx| a.update(cx, |this, cx| this.start_renaming(&e, window, cx)));
            });
            let audio = menu_entry.audio.clone().filter(|p| p.exists());
            let (a, e) = (menu_app.clone(), menu_entry.clone());
            let delete = PopupMenuItem::new(tr("Borrar…", "Delete…"))
                .danger()
                .on_click(move |_, window, cx| a.update(cx, |this, cx| this.ask_to_delete(e.clone(), window, cx)));
            let menu = menu.item(rename);
            let menu = match audio {
                Some(path) => menu.item(
                    PopupMenuItem::new(tr("Mostrar el audio en el Finder", "Show the audio in Finder"))
                        .on_click(move |_, _, cx| cx.reveal_path(&path)),
                ),
                None => menu,
            };
            menu.separator().item(delete)
        });
    div().w_full().child(line).into_any_element()
}
