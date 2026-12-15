//! The first use: where models go, which one, and getting it.
use crate::hub::{hub, use_model};
use crate::i18n::{fill, size, tr};
use crate::settings;
use crate::ui::settings::{about, choose_folder, model_facts};
use crate::ui::theme::{self, icon};
use crate::workspace::Workspace;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use transcriber_engine::models::{Model, store};

/// What suits most people: light, fast, accurate in Spanish, and the most accurate.
const SUGGESTED: [&str; 4] =
    ["cohere-transcribe-2.0-nano/Q8_0", "parakeet-ultra/Q8_0", "whisper-large-v3/Q8_0", "cohere-transcribe-2.0/Q8_0"];

impl Workspace {
    pub fn welcome(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chosen = settings::get(cx).model().id;
        let missing = settings::get(cx).missing();
        let total: u64 = missing.iter().map(|m| m.bytes).sum();
        let busy = hub(cx).read(cx).job.is_some();
        let p = theme::palette(cx);
        let offered: Vec<Model> = SUGGESTED.iter().filter_map(|id| store().find(id)).collect();
        let rows = offered.into_iter().enumerate().map(|(i, m)| {
            let on = m.id == chosen;
            let (hover, accent) = (p.hover, p.accent_text);
            let pick = m.clone();
            div()
                .id(("suggested", i))
                .test_support()
                .flex()
                .items_center()
                .gap(theme::space(3.))
                .px(theme::space(4.))
                .py(theme::space(3.))
                .cursor_pointer()
                .when(i > 0, |d| d.border_t_1().border_color(cx.theme().border))
                .map(|d| if on { d.bg(p.selected) } else { d.hover(move |s| s.bg(hover)) })
                .child(icon(if on { "circle-check" } else { "circle" }).text_color(if on {
                    accent
                } else {
                    cx.theme().muted_foreground
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::MEDIUM).child(m.name.clone()))
                        .child(theme::note(about(&m), cx)),
                )
                .child(div().flex().gap(theme::space(1.)).children(model_facts(&m, cx)))
                .on_click(move |_, _, cx| use_model(&pick, cx))
        });
        let rows: Vec<_> = rows.collect();
        let done = move |cx: &mut App| settings::change(cx, |s| s.welcomed = true);
        div().id("welcome").size_full().overflow_y_scroll().child(
            div().min_h_full().flex().items_center().justify_center().p(theme::space(8.)).child(
                div()
                    .w_full()
                    .max_w(px(660.))
                    .flex()
                    .flex_col()
                    .gap(theme::space(5.))
                    .child(theme::title(tr("Elige el modelo que transcribirá por ti", "Choose the model that will transcribe for you")))
                    .child(theme::note(
                        tr(
                            "Se descarga una vez y trabaja en esta Mac, sin conexión: tu audio no sale de aquí. Puedes cambiarlo o añadir otros cuando quieras.",
                            "It's downloaded once and works on this Mac, offline: your audio never leaves it. You can change it or add others at any time.",
                        ),
                        cx,
                    ))
                    .child(theme::card(cx).overflow_hidden().children(rows))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::space(3.))
                            .child(icon("folder").small().text_color(cx.theme().muted_foreground))
                            .child(div().flex_1().min_w_0().truncate().text_size(theme::type_size(theme::DETAIL)).child(
                                store().folder().display().to_string(),
                            ))
                            .child(
                                Button::new("welcome-folder")
                                    .small()
                                    .outline()
                                    .label(tr("Guardar en otra carpeta…", "Keep it in another folder…"))
                                    .disabled(busy)
                                    .on_click(|_, window, cx| choose_folder(window, cx)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::space(3.))
                            .child(
                                Button::new("welcome-go")
                                    .primary()
                                    .label(if missing.is_empty() {
                                        tr("Empezar", "Start").to_owned()
                                    } else {
                                        fill(tr("Descargar y empezar ({})", "Download and start ({})"), size(total))
                                    })
                                    .on_click(move |_, _, cx| {
                                        let missing = missing.clone();
                                        hub(cx).update(cx, |hub, cx| hub.download(missing, None, cx));
                                        done(cx);
                                    }),
                            )
                            .child(
                                Button::new("welcome-later")
                                    .ghost()
                                    .label(tr("Ahora no", "Not now"))
                                    .on_click(move |_, _, cx| done(cx)),
                            ),
                    ),
            ),
        )
    }
}
