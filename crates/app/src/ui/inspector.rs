//! Beside the transcript: who speaks, how it's shown, and how it was made.
use crate::document::Document;
use crate::i18n::{fill, tr};
use crate::settings::{self, View};
use crate::transcript::{clock, fill_quad, name, speaker_colour};
use crate::ui::theme::{self, BAR, icon, note};
use crate::when;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Selectable, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use transcriber_core::export::paragraphs;
use transcriber_core::language;
use transcriber_core::speakers::{Part, Speakers, Suggestion, Voices, Who};
use transcriber_core::types::join_words;
use transcriber_engine::models::{Times, store};
use transcriber_engine::session::Transcript;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Speakers,
    View,
    Info,
}

/// A stretch of one speaker talking.
#[derive(Clone)]
struct Clip {
    start: f64,
    end: f64,
    text: String,
}

struct Person {
    id: usize,
    name: String,
    hue: usize,
    /// Part of someone else: its note, or the voice done.
    part: Option<Part>,
    seconds: f64,
}

pub struct Inspector {
    document: Entity<Document>,
    page: Page,
    /// The speaker being looked at.
    open: Option<usize>,
    name: Entity<InputState>,
    /// The note of a part, or the character of a voice.
    detail: Entity<InputState>,
    /// Joining them to someone: `Some(true)` as a voice that person does.
    joining: Option<bool>,
    /// Which clips are offered: more are shown by moving on.
    offset: usize,
}

fn clips(t: &Transcript, id: usize) -> Vec<Clip> {
    paragraphs(&t.segments, |s| t.speakers.resolve(s))
        .iter()
        .filter(|p| p.speaker == Some(id))
        .map(|p| Clip {
            start: p.words[0].start,
            end: p.words[p.words.len() - 1].end,
            text: join_words(p.words.iter().copied()),
        })
        .collect()
}

/// Everyone heard, those who talk most first, each followed by their parts.
fn people(t: &Transcript) -> Vec<Person> {
    let mut seconds = std::collections::HashMap::<usize, f64>::new();
    for p in paragraphs(&t.segments, |s| t.speakers.resolve(s)) {
        if let Some(s) = p.speaker {
            *seconds.entry(s).or_default() += p.words[p.words.len() - 1].end - p.words[0].start;
        }
    }
    let person = |id: usize| Person {
        id,
        name: name(t, id),
        hue: t.speakers.behind(id),
        part: t.speakers.get(id).and_then(|s| s.under.clone()).map(|u| u.1),
        seconds: seconds.get(&id).copied().unwrap_or(0.0),
    };
    let heads = t.speakers.iter().filter(|(_, s)| s.under.is_none());
    let mut heads: Vec<Person> = heads.map(|(id, _)| person(id)).collect();
    heads.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    let with_parts = |h: Person| {
        let parts: Vec<Person> = t.speakers.parts(h.id).into_iter().map(person).collect();
        std::iter::once(h).chain(parts)
    };
    heads.into_iter().flat_map(with_parts).collect()
}

fn who_name(t: &Transcript, who: &Who) -> String {
    match who {
        Who::Saved(n) => n.clone(),
        Who::Here(i) => name(t, *i),
    }
}

impl Inspector {
    pub fn new(document: Entity<Document>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&document, |_, _, cx| cx.notify()).detach();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Nombre", "Name")));
        cx.subscribe(&name, |this, input, e: &InputEvent, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                let text = input.read(cx).value();
                this.rename(&text, cx);
            }
        })
        .detach();
        let detail = cx.new(|cx| InputState::new(window, cx));
        Self { document, page: Page::Speakers, open: None, name, detail, joining: None, offset: 0 }
    }

    /// Opens a speaker, ready to be named.
    pub fn look_at(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (id, own, detail) = {
            let t = self.document.read(cx).shared.read();
            let id = t.speakers.resolve(id);
            let s = t.speakers.get(id);
            let detail = match s.and_then(|s| s.under.as_ref()) {
                Some((_, Part::Same { note })) => note.clone(),
                Some((_, Part::Voice { character })) => character.clone(),
                None => String::new(),
            };
            (id, s.and_then(|s| s.name.clone()).unwrap_or_default(), detail)
        };
        (self.page, self.open, self.joining, self.offset) = (Page::Speakers, Some(id), None, 0);
        self.name.update(cx, |i, cx| i.set_value(own, window, cx));
        self.detail.update(cx, |i, cx| i.set_value(detail, window, cx));
        self.name.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Speakers, &mut Voices)) {
        self.document.read(cx).shared.clone().edit_speakers(f);
        cx.notify();
    }

    fn rename(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(id) = self.open.take().filter(|_| !text.trim().is_empty()) {
            self.edit(cx, |s, v| s.rename(id, text, v));
        }
        cx.notify();
    }

    fn accept(&mut self, id: usize, who: &Who, cx: &mut Context<Self>) {
        self.edit(cx, |s, v| match who {
            Who::Saved(name) => s.rename(id, name, v),
            Who::Here(other) => s.put_under(id, *other, Part::Same { note: String::new() }, v),
        });
    }

    fn join(&mut self, id: usize, to: usize, cx: &mut Context<Self>) {
        let text = self.detail.read(cx).value().trim().to_owned();
        let voice = self.joining.take() == Some(true);
        let part = if voice { Part::Voice { character: text } } else { Part::Same { note: text } };
        self.edit(cx, |s, v| s.put_under(id, to, part, v));
    }

    fn speakers(&self, cx: &mut Context<Self>) -> AnyElement {
        let shared = self.document.read(cx).shared.clone();
        let t = shared.read();
        let everyone = people(&t);
        if everyone.is_empty() {
            let text = if self.document.read(cx).is_running() {
                tr("Los hablantes aparecerán aquí.", "Speakers will appear here.")
            } else {
                tr(
                    "Esta transcripción no distingue hablantes. Actívalo antes de transcribir.",
                    "This transcript doesn't tell speakers apart. Turn that on before transcribing.",
                )
            };
            return div().p(theme::space(4.)).child(note(text, cx)).into_any_element();
        }
        // speakers not decided yet whose best guess is well ahead of the next
        let guesses: Vec<(usize, Suggestion, bool, String)> = everyone
            .iter()
            .filter(|p| p.part.is_none() && t.speakers.get(p.id).is_some_and(|s| s.name.is_none()))
            .filter_map(|p| {
                let (top, clear) = t.speakers.best_guess(p.id, &t.voices)?;
                let shown = who_name(&t, &top.who);
                Some((p.id, top, clear, shown))
            })
            .collect();
        drop(t);
        let clear: Vec<(usize, Who)> = guesses.iter().filter(|g| g.2).map(|g| (g.0, g.1.who.clone())).collect();
        let total: f64 = everyone.iter().map(|p| p.seconds).sum::<f64>().max(0.1);
        let rows = everyone.iter().map(|p| {
            let id = p.id;
            let open = self.open == Some(id);
            let label = match &p.part {
                Some(Part::Same { note }) if note.is_empty() => tr("misma persona", "same person").to_owned(),
                Some(Part::Same { note }) => note.clone(),
                _ => p.name.clone(),
            };
            let colour = speaker_colour(p.hue, cx);
            let hover = cx.theme().accent;
            let head = div()
                .id(("person", id))
                .test_support()
                .flex()
                .items_center()
                .gap(theme::space(2.))
                .px(theme::space(2.))
                .h(theme::row(34.))
                .rounded(theme::corner(6.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .when(p.part.is_some(), |d| d.ml(theme::space(5.)))
                .child(div().size(px(9.)).rounded_full().flex_none().bg(colour))
                .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(label))
                .child(note(clock(p.seconds), cx))
                .child(
                    icon(if open { "chevron-down" } else { "chevron-right" })
                        .xsmall()
                        .text_color(cx.theme().muted_foreground),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.open == Some(id) {
                        this.open = None;
                        cx.notify();
                    } else {
                        this.look_at(id, window, cx);
                    }
                }));
            let guess = guesses.iter().find(|g| g.0 == id).map(|g| self.guess(id, &g.1, &g.3, cx));
            div()
                .flex()
                .flex_col()
                .child(head)
                .when(p.part.is_none() && !open, |d| {
                    // how much of the talk is theirs
                    let part = (p.seconds / total) as f32;
                    d.child(
                        div()
                            .mx(theme::space(2.))
                            .mb(theme::space(1.))
                            .h(px(3.))
                            .rounded_full()
                            .bg(cx.theme().muted)
                            .child(div().h_full().w(relative(part)).rounded_full().bg(colour)),
                    )
                })
                .children(guess)
                .when(open, |d| d.child(self.person(p, &everyone, cx)))
        });
        let rows: Vec<AnyElement> = rows.map(IntoElement::into_any_element).collect();
        div()
            .flex()
            .flex_col()
            .gap(theme::space(1.))
            .p(theme::space(2.))
            .when(clear.len() > 1, |d| {
                d.child(
                    Button::new("accept-clear")
                        .small()
                        .outline()
                        .label(fill(tr("Aceptar {} sugerencias claras", "Take {} clear suggestions"), clear.len()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            clear.iter().for_each(|(id, who)| this.accept(*id, who, cx));
                        })),
                )
            })
            .children(rows)
            .into_any_element()
    }

    fn guess(&self, id: usize, s: &Suggestion, shown: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (yes, no) = (s.who.clone(), s.who.clone());
        div()
            .flex()
            .items_center()
            .gap(theme::space(1.))
            .pl(px(26.))
            .pr(theme::space(2.))
            .pb(theme::space(1.))
            .child(div().flex_1().min_w_0().truncate().text_size(theme::type_size(theme::DETAIL)).child(format!(
                "{}  {:.0} %",
                fill(tr("¿Es {}?", "Is it {}?"), shown),
                s.similarity * 100.
            )))
            .child(
                Button::new(("yes", id))
                    .xsmall()
                    .outline()
                    .label(tr("Sí", "Yes"))
                    .on_click(cx.listener(move |this, _, _, cx| this.accept(id, &yes, cx))),
            )
            .child(
                Button::new(("no", id))
                    .xsmall()
                    .ghost()
                    .label("No")
                    .on_click(cx.listener(move |this, _, _, cx| this.edit(cx, |s, _| s.reject(id, &no)))),
            )
    }

    /// Everything about one speaker: naming them, hearing them, and joining them to another.
    fn person(&self, p: &Person, everyone: &[Person], cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = p.id;
        let (here, part, recognised, known, duration, playable) = {
            let d = self.document.read(cx);
            let t = d.shared.read();
            let s = t.speakers.get(id);
            (
                clips(&t, id),
                s.and_then(|s| s.under.clone()),
                s.is_some_and(|s| s.auto),
                t.voices.people.iter().map(|v| v.name.clone()).collect::<Vec<_>>(),
                t.loudness.duration().max(0.1),
                d.player.is_some(),
            )
        };
        let spans: Vec<(f64, f64)> = here.iter().map(|c| (c.start, c.end)).collect();
        let (hue, track) = (speaker_colour(p.hue, cx), cx.theme().muted);
        let strip = canvas(
            |_, _, _| {},
            move |b, (), window, _| {
                window.paint_quad(fill_quad(b, track).corner_radii(px(3.)));
                for (from, to) in &spans {
                    let x = b.origin.x + b.size.width * (from / duration) as f32;
                    let w = (b.size.width * ((to - from) / duration) as f32).max(px(1.5));
                    window.paint_quad(fill_quad(Bounds::new(point(x, b.origin.y), size(w, b.size.height)), hue));
                }
            },
        )
        .w_full()
        .h(px(8.));

        // the longest turn first, then the others as they come
        let mut order = here;
        let length = |c: &Clip| c.end - c.start;
        if let Some(longest) = (0..order.len()).max_by(|&a, &b| length(&order[a]).total_cmp(&length(&order[b]))) {
            let clip = order.remove(longest);
            order.insert(0, clip);
        }
        let shown: Vec<Clip> = order.iter().cycle().skip(self.offset).take(order.len().min(3)).cloned().collect();
        let clips = shown.into_iter().enumerate().map(|(i, c)| {
            let (start, end, span) = (c.start, c.end.min(c.start + 15.0), (c.start, c.end));
            div()
                .flex()
                .items_center()
                .gap(theme::space(1.))
                .child(
                    Button::new(("clip", i))
                        .xsmall()
                        .ghost()
                        .icon(icon("play"))
                        .tooltip(clock(start))
                        .disabled(!playable)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.document.update(cx, |d, cx| d.play_span(start, end, cx));
                        })),
                )
                .child(div().flex_1().min_w_0().truncate().text_size(theme::type_size(theme::NOTE)).child(c.text))
                .child(
                    Button::new(("not", i))
                        .xsmall()
                        .ghost()
                        .icon(icon("user-x"))
                        .tooltip(tr("No es esta persona", "Not them"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            // say who in the transcript, with those words picked
                            this.document.update(cx, |d, cx| d.pick(span, cx));
                        })),
                )
        });
        let clips: Vec<AnyElement> = clips.map(IntoElement::into_any_element).collect();

        let naming = part.is_none().then(|| {
            let names = known.into_iter().filter(|n| *n != p.name).take(6).enumerate().map(|(i, n)| {
                let label = n.clone();
                Button::new(("known", i))
                    .xsmall()
                    .outline()
                    .label(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.rename(&n, cx)))
            });
            div()
                .flex()
                .flex_col()
                .gap(theme::space(2.))
                .child(
                    div()
                        .flex()
                        .gap(theme::space(2.))
                        .child(div().flex_1().child(Input::new(&self.name).small()))
                        .child(Button::new("save-name").small().primary().label(tr("Guardar", "Save")).on_click(
                            cx.listener(|this, _, _, cx| {
                                let text = this.name.read(cx).value();
                                this.rename(&text, cx);
                            }),
                        )),
                )
                .child(div().flex().flex_wrap().gap(theme::space(1.)).children(names))
        });
        let is_same = matches!(part, Some((_, Part::Same { .. })));
        let noting = is_same.then(|| {
            div().flex().gap(theme::space(2.)).child(div().flex_1().child(Input::new(&self.detail).small())).child(
                Button::new("save-note").small().outline().label(tr("Guardar nota", "Save note")).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let text = this.detail.read(cx).value();
                        this.edit(cx, |s, _| s.set_note(id, &text));
                    }),
                ),
            )
        });
        let apart = (part.is_some() || recognised).then(|| {
            Button::new("apart")
                .small()
                .ghost()
                .icon(icon("unlink"))
                .label(tr("Es otra persona", "It's someone else"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.edit(cx, |s, v| s.set_apart(id, v));
                    this.look_at(id, window, cx);
                }))
        });
        let others: Vec<(usize, String)> =
            everyone.iter().filter(|o| o.part.is_none() && o.id != id).map(|o| (o.id, o.name.clone())).collect();
        let joining = (part.is_none() && !others.is_empty()).then(|| match self.joining {
            None => {
                let ask = |key, label, voice| {
                    Button::new(key).small().ghost().label(label).on_click(cx.listener(move |this, _, _, cx| {
                        this.joining = Some(voice);
                        cx.notify();
                    }))
                };
                div()
                    .flex()
                    .flex_wrap()
                    .child(ask("same", tr("Es la misma persona que…", "The same person as…"), false))
                    .child(ask("voice", tr("Es una voz que hace…", "A voice done by…"), true))
                    .into_any_element()
            }
            Some(voice) => {
                let what = if voice {
                    tr("Personaje (opcional) y quién lo hace:", "Character (optional), and who does it:")
                } else {
                    tr(
                        "Nota (opcional, como «por teléfono») y quién es:",
                        "Note (optional, like “on the phone”), and who it is:",
                    )
                };
                let to = others.into_iter().map(|(to, n)| {
                    Button::new(("join", to))
                        .xsmall()
                        .outline()
                        .label(n)
                        .on_click(cx.listener(move |this, _, _, cx| this.join(id, to, cx)))
                });
                let to: Vec<Button> = to.collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::space(2.))
                    .child(note(what, cx))
                    .child(Input::new(&self.detail).small())
                    .child(div().flex().flex_wrap().gap(theme::space(1.)).children(to).child(
                        Button::new("join-none").xsmall().ghost().label(tr("Cancelar", "Cancel")).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.joining = None;
                                cx.notify();
                            }),
                        ),
                    ))
                    .into_any_element()
            }
        });
        div()
            .flex()
            .flex_col()
            .gap(theme::space(3.))
            .px(theme::space(2.))
            .pt(theme::space(1.))
            .pb(theme::space(4.))
            .children(naming)
            .children(noting)
            .child(strip)
            .child(div().flex().flex_col().children(clips))
            .when(order.len() > 3, |d| {
                d.child(div().flex().child(
                    Button::new("more-clips").xsmall().ghost().label(tr("Otros fragmentos", "Other clips")).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.offset += 3;
                            cx.notify();
                        }),
                    ),
                ))
            })
            .children(apart.map(|b| div().flex().child(b)))
            .children(joining)
    }

    fn view_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let s = settings::get(cx).clone();
        let line = |label: &'static str, control: AnyElement| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(theme::space(3.))
                .h(theme::row(36.))
                .child(label)
                .child(control)
        };
        let columns = [(1, "1"), (2, "2"), (3, "3"), (0, tr("Auto", "Auto"))].map(|(n, label)| {
            Button::new(("columns", usize::from(n)))
                .xsmall()
                .ghost()
                .label(label)
                .selected(s.columns == n)
                .on_click(move |_, _, cx| settings::change(cx, |s| s.columns = n))
        });
        let size = |id, name, by: f32| {
            Button::new(id).xsmall().ghost().icon(icon(name)).on_click(move |_, _, cx| {
                settings::change(cx, |s| s.text_size = (s.text_size + by).clamp(12.0, 28.0));
            })
        };
        div()
            .flex()
            .flex_col()
            .p(theme::space(4.))
            .child(line(
                tr("Tamaño de letra", "Text size"),
                div()
                    .flex()
                    .items_center()
                    .gap(theme::space(1.))
                    .child(size("smaller", "minus", -1.0))
                    .child(div().w(px(22.)).text_center().child(format!("{:.0}", s.text_size)))
                    .child(size("larger", "plus", 1.0))
                    .into_any_element(),
            ))
            .child(line(tr("Columnas", "Columns"), div().flex().children(columns).into_any_element()))
            .child(line(
                tr("Onda sobre las palabras", "Waveform over the words"),
                Switch::new("waveform")
                    .checked(s.waveform)
                    .on_click(|on: &bool, _, cx| settings::change(cx, |s| s.waveform = *on))
                    .into_any_element(),
            ))
            .when(s.view == View::Timeline, |d| {
                d.child(line(
                    tr("Palabras en una línea", "Words on one line"),
                    Switch::new("one-lane")
                        .checked(s.one_lane)
                        .on_click(|on: &bool, _, cx| settings::change(cx, |s| s.one_lane = *on))
                        .into_any_element(),
                ))
            })
    }

    fn info_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let d = self.document.read(cx);
        let (e, running) = (d.entry.clone(), d.is_running());
        let (duration, words) = {
            let t = d.shared.read();
            (t.loudness.duration().max(e.duration), t.segments.iter().map(|s| s.words.len()).sum::<usize>())
        };
        let model = store().find(&e.model);
        let times = match model.as_ref().map(|m| m.times) {
            Some(Times::Word) => tr("Exactos", "Exact"),
            Some(Times::Token) => tr("Por fragmentos de palabra", "From pieces of words"),
            Some(Times::Segment) => tr("Aproximados, por frase", "Approximate, by sentence"),
            Some(Times::None) => tr("Aproximados", "Approximate"),
            None => "—",
        };
        let again = e.audio.clone().filter(|p| !running && p.exists()).map(|_| {
            div()
                .flex()
                .flex_col()
                .gap(theme::space(2.))
                .pt(theme::space(4.))
                .child(
                    Button::new("again")
                        .outline()
                        .icon(icon("refresh-cw"))
                        .label(tr("Transcribir de nuevo", "Transcribe again"))
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(crate::TranscribeAgain), cx)),
                )
                .child(note(
                    fill(
                        tr(
                            "Con {}. Con otro modelo se guarda aparte, para poder comparar.",
                            "With {}. With another model it's kept apart, so you can compare.",
                        ),
                        settings::get(cx).model().name,
                    ),
                    cx,
                ))
        });
        let language = e.language.as_deref().and_then(language::name).unwrap_or("—");
        div()
            .flex()
            .flex_col()
            .gap(theme::space(2.))
            .p(theme::space(4.))
            .child(theme::fact(tr("Fecha", "Date"), when::full(e.created_at), cx))
            .child(theme::fact(tr("Duración", "Length"), clock(duration), cx))
            .child(theme::fact(tr("Palabras", "Words"), words.to_string(), cx))
            .child(theme::fact(tr("Idioma", "Language"), language, cx))
            .child(theme::fact(tr("Modelo", "Model"), model.map_or(e.model.clone(), |m| m.name), cx))
            .child(theme::fact(tr("Tiempos", "Word times"), times, cx))
            .children(e.speed.map(|s| {
                theme::fact(tr("Velocidad", "Speed"), fill(tr("{}× tiempo real", "{}× real time"), s.round()), cx)
            }))
            .children(again)
    }
}

impl Render for Inspector {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |id, label, page| {
            Button::new(id).small().ghost().label(label).selected(self.page == page).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.page = page;
                    cx.notify();
                },
            ))
        };
        let bar = theme::drag_area("inspector-bar")
            .h(px(BAR))
            .flex_none()
            .flex()
            .items_center()
            .gap(theme::space(1.))
            .map(|d| if theme::is_mirrored(cx) { d.pl(px(theme::BUTTONS)) } else { d.px(theme::space(3.)) })
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                theme::controls()
                    .gap(theme::space(1.))
                    .child(tab("speakers-tab", tr("Hablantes", "Speakers"), Page::Speakers))
                    .child(tab("view-tab", tr("Ver", "View"), Page::View))
                    .child(tab("info-tab", "Info", Page::Info)),
            );
        let page = match self.page {
            Page::Speakers => self.speakers(cx),
            Page::View => self.view_page(cx).into_any_element(),
            Page::Info => self.info_page(cx).into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(div().id("inspector-page").flex_1().min_h_0().overflow_y_scroll().child(page))
    }
}
