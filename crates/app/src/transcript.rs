//! The transcript: lines of words, with the waveform and the speakers marked, in one or more columns.
use crate::document::{Document, Event};
use crate::i18n::{fill, tr};
use crate::settings::{self, Settings, View};
use crate::skins::{Label, Wave};
use crate::ui::player::trace;
use crate::ui::theme;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::HashMap;
use std::rc::Rc;
use transcriber_core::layout::{self, Line, Pace, Piece, Placed, Style};
use transcriber_engine::session::Transcript;

const MARGIN: f32 = 24.0;
const COLUMN_GAP: f32 = 48.0;
/// The narrowest a column gets by itself, at 16 px type.
const COLUMN: f32 = 460.0;
/// The widest a lone column of Script gets: longer lines are hard to follow.
const WIDEST: f32 = 820.0;

pub fn speaker_colour(speaker: usize, cx: &App) -> Hsla {
    let all = &theme::look(cx).speakers;
    all[speaker % all.len()]
}

pub fn clock(t: f64) -> String {
    let t = t as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}

/// A speaker's name as shown: their own, the person's they're part of, or whose voice they do.
pub fn name(t: &Transcript, id: usize) -> String {
    let id = t.speakers.person(id);
    if let Some(character) = t.speakers.character(id) {
        let person = name(t, t.speakers.behind(id));
        let character = if character.is_empty() { tr("otra voz", "a voice") } else { character };
        return format!("{person} {} {character}", tr("como", "as"));
    }
    let named = t.speakers.get(id).and_then(|s| s.name.clone());
    named.unwrap_or_else(|| fill(tr("Hablante {}", "Speaker {}"), t.speakers.number(id)))
}

/// What the lines were laid out for; they're done again when any of it changes.
#[derive(Clone, PartialEq)]
struct Key {
    version: u64,
    style: Style,
    columns: usize,
    height: f32,
    speakers: bool,
    /// The type's name.
    font: SharedString,
}

#[derive(Clone, Copy)]
struct Sizes {
    zoom: f32,
    strip: f32,
    /// Room above the words for the names of who speaks (Timeline).
    names: f32,
    gap: f32,
}

impl Sizes {
    fn new(style: Style, speakers: bool) -> Self {
        let zoom = style.size / 16.0;
        Self {
            zoom,
            strip: if style.waveform { 30.0 * zoom } else { 0.0 },
            names: if speakers && style.pace != Pace::Script { 18.0 * zoom } else { 0.0 },
            gap: if style.waveform || style.pace != Pace::Script { 10.0 * zoom } else { 0.0 },
        }
    }

    fn row(&self) -> f32 {
        26.0 * self.zoom
    }

    fn height(&self, line: &Line) -> f32 {
        match line {
            Line::Heading { .. } => 34.0 * self.zoom,
            Line::Gap { .. } => 28.0 * self.zoom,
            Line::Translation { paragraph_end, .. } => (if *paragraph_end { 32.0 } else { 22.0 }) * self.zoom,
            Line::Words { lanes, paragraph_end, .. } => {
                let end = if *paragraph_end { 8.0 * self.zoom } else { 0.0 };
                self.strip + self.names + self.row() * f32::from(*lanes) + self.gap + end
            }
        }
    }
}

/// The lines as laid out, and where the reader is.
pub struct Shown {
    pub list: ListState,
    /// What each entry of the list shows: one line, or a page of columns of lines.
    items: Rc<Vec<Vec<Line>>>,
    key: Option<Key>,
    area: Size<Pixels>,
    widths: HashMap<String, f32>,
    widths_at: f32,
}

impl Shown {
    pub fn new() -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(600.));
        list.set_follow_mode(FollowMode::Tail);
        Self { list, items: Rc::default(), key: None, area: Size::default(), widths: HashMap::new(), widths_at: 0.0 }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Scrolls to time `t`, if it isn't in view.
    pub fn reveal(&self, t: f64) {
        let spans = |item: &Vec<Line>| item.iter().any(|l| (l.span().0..l.span().1).contains(&t));
        if let Some(i) = self.items.iter().position(spans) {
            self.list.scroll_to_reveal_item(i);
        }
    }
}

/// Words picked by dragging across them, to say who said them.
#[derive(Clone, Copy, PartialEq)]
pub struct Selection {
    anchor: (f64, f64),
    head: (f64, f64),
}

impl Selection {
    pub fn span(&self) -> (f64, f64) {
        (self.anchor.0.min(self.head.0), self.anchor.1.max(self.head.1))
    }
}

fn style(settings: &Settings, width: f32, zoom: f32) -> Style {
    let pace = match settings.view {
        View::Script => Pace::Script,
        View::Timeline => Pace::Timeline { one_lane: settings.one_lane },
    };
    Style { pace, waveform: settings.waveform, width, size: 16.0 * zoom }
}

impl Document {
    /// Brings the lines up to date with the transcript, the settings and the window.
    fn lay_out(&mut self, window: &mut Window, cx: &App) {
        let settings = settings::get(cx);
        let area = (f32::from(self.shown.area.width) - 2.0 * MARGIN, f32::from(self.shown.area.height));
        if area.0 < 100.0 {
            return;
        }
        let zoom = settings.text_size / 16.0 * if self.full { 1.25 } else { 1.0 };
        let fit = ((area.0 + COLUMN_GAP) / (COLUMN * zoom + COLUMN_GAP)) as usize;
        let columns = match settings.columns {
            0 if area.1 < 240.0 => 1,
            0 => fit.clamp(1, 4),
            n => usize::from(n),
        };
        let mut width = (area.0 - COLUMN_GAP * (columns - 1) as f32) / columns as f32;
        if columns == 1 && settings.view == View::Script {
            width = width.min(WIDEST * zoom);
        }
        let style = style(settings, width, zoom);
        let version = self.shared.version().wrapping_add(self.translation.version << 32);
        let speakers = !self.spans.is_empty();
        let mut font = window.text_style().font();
        if let Some(own) = &theme::look(cx).transcript_font {
            font.family = own.clone();
        }
        let family = font.family.clone();
        let height = if columns > 1 { area.1 } else { 0.0 };
        let key = Key { version, style, columns, height, speakers, font: family };
        if self.shown.key.as_ref() == Some(&key) {
            return;
        }
        if self.shown.widths_at != style.size || self.shown.key.as_ref().is_none_or(|k| k.font != key.font) {
            self.shown.widths.clear();
            self.shown.widths_at = style.size;
        }
        let text = window.text_system().clone();
        let widths = &mut self.shown.widths;
        let mut measure = |word: &str| {
            *widths.entry(word.to_owned()).or_insert_with(|| {
                let run = TextRun { len: word.len(), font: font.clone(), ..Default::default() };
                f32::from(text.shape_line(word.to_owned().into(), px(style.size), &[run], None).width)
            })
        };
        let lines = {
            let t = self.shared.read();
            let translated = |s: &str| self.translation.done.get(s).cloned().flatten();
            layout::layout(&t.segments, &t.pending, |s| t.speakers.person(s), style, &mut measure, &translated)
        };
        let items: Vec<Vec<Line>> = if columns == 1 {
            lines.into_iter().map(|l| vec![l]).collect()
        } else {
            let sizes = Sizes::new(style, speakers);
            let ranges = layout::columns(&lines, area.1 - 24.0, |l| sizes.height(l));
            // a page is `columns` ranges; they follow one another, so a page is one run of lines
            ranges.chunks(columns).map(|page| lines[page[0].start..page[page.len() - 1].end].to_vec()).collect()
        };
        let same = self.shown.items.iter().zip(&items).take_while(|(a, b)| a == b).count();
        let restyled = self.shown.key.as_ref().is_none_or(|k| Key { version, ..k.clone() } != key);
        if restyled {
            self.shown.list.reset(items.len());
        } else if same < self.shown.items.len() || same < items.len() {
            self.shown.list.splice(same..self.shown.items.len(), items.len() - same);
        }
        self.shown.items = Rc::new(items);
        self.shown.key = Some(key);
    }

    pub fn transcript(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.lay_out(window, cx);
        let app = cx.entity();
        let measure_area = canvas(
            move |bounds, _, cx| {
                app.update(cx, |this, cx| {
                    if this.shown.area != bounds.size {
                        this.shown.area = bounds.size;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| {},
        );
        let empty = self.shown.is_empty();
        let (app, items, key) = (cx.entity(), self.shown.items.clone(), self.shown.key.clone());
        let lines = list(self.shown.list.clone(), move |i, _, cx| match (items.get(i), &key) {
            (Some(item), Some(key)) => page(&app, i, item, key, cx),
            _ => div().into_any_element(),
        });
        let look = theme::look(cx);
        let picture = look.picture.clone().map(|(picture, opacity)| {
            let picture = img(ImageSource::Image(picture)).size_full().object_fit(ObjectFit::Cover);
            div().absolute().size_full().overflow_hidden().opacity(opacity).child(picture)
        });
        let ahead = self.shared.read().progress.is_some();
        let follow = !empty && !ahead && self.is_running() && !self.shown.list.is_following_tail();
        let blank = empty.then(|| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .px(theme::space(8.))
                .text_color(cx.theme().muted_foreground)
                .child(self.blank(cx))
        });
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(measure_area.absolute().size_full())
            .children(blank)
            .children(picture)
            .when(!empty, |d| d.child(lines.size_full()))
            .children(follow.then(|| {
                div().absolute().bottom_3().right_5().child(
                    Button::new("follow")
                        .small()
                        .primary()
                        .label(tr("Seguir lo último", "Follow the latest"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shown.list.set_follow_mode(FollowMode::Tail);
                            this.shown.list.scroll_to_end();
                            cx.notify();
                        })),
                )
            }))
            .children(self.who_said(cx))
    }

    /// Picks the words between two times, to say who said them.
    pub fn pick(&mut self, span: (f64, f64), cx: &mut Context<Self>) {
        self.selection = Some(Selection { anchor: span, head: span });
        self.shown.reveal(span.0);
        cx.notify();
    }

    /// With words picked: whose they are.
    fn who_said(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let span = self.selection?.span();
        let people: Vec<(usize, String)> = {
            let t = self.shared.read();
            let on_their_own = t.speakers.iter().filter(|(i, _)| t.speakers.person(*i) == *i);
            on_their_own.map(|(i, _)| (i, name(&t, i))).collect()
        };
        let give = |id: ElementId, label: String, to: Option<usize>| {
            Button::new(id)
                .small()
                .outline()
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| this.give(span, to, cx)))
        };
        Some(
            div()
                .absolute()
                .bottom_3()
                .left_6()
                .right_6()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(theme::space(2.))
                .p(theme::space(3.))
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().popover)
                .child(tr("¿Quién dijo esto?", "Who said this?"))
                .children(people.into_iter().map(|(i, n)| give(("give", i).into(), n, Some(i))))
                .child(give("give-new".into(), tr("Alguien nuevo", "Someone new").into(), None))
                .child(Button::new("give-none").small().ghost().label(tr("Cancelar", "Cancel")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.selection = None;
                        cx.notify();
                    },
                ))),
        )
    }
}

/// An entry of the list: a line, or lines set in columns.
fn page(app: &Entity<Document>, index: usize, item: &[Line], key: &Key, cx: &mut App) -> AnyElement {
    let sizes = Sizes::new(key.style, key.speakers);
    let mut at = 0;
    let mut draw = |lines: &[Line], cx: &mut App| -> Vec<AnyElement> {
        lines
            .iter()
            .map(|l| {
                at += 1;
                draw_line(app, (index, at), l, key, sizes, cx)
            })
            .collect()
    };
    if key.columns == 1 {
        // the type the words were measured in: a list's entries don't take their parent's
        return div().px(px(MARGIN)).font_family(key.font.clone()).children(draw(item, cx)).into_any_element();
    }
    let ranges = layout::columns(item, key.height - 24.0, |l| sizes.height(l));
    div()
        .h(px(key.height))
        .font_family(key.font.clone())
        .w_full()
        .flex()
        .gap(px(COLUMN_GAP))
        .px(px(MARGIN))
        .pt(px(12.))
        .children(ranges.into_iter().map(|r| div().w(px(key.style.width)).children(draw(&item[r], cx))))
        .into_any_element()
}

fn draw_line(
    app: &Entity<Document>,
    id: (usize, usize),
    line: &Line,
    key: &Key,
    sizes: Sizes,
    cx: &mut App,
) -> AnyElement {
    let faint = cx.theme().muted_foreground;
    let id = ElementId::from(SharedString::from(format!("line-{}-{}", id.0, id.1)));
    let base = div().id(id).relative().w(px(key.style.width)).h(px(sizes.height(line))).flex_none();
    let small = px(13.0 * sizes.zoom);
    match line {
        Line::Gap { from, to } => base
            .text_size(small)
            .text_color(faint)
            .child(format!("{} · {}–{}", tr("sin palabras", "no words"), clock(*from), clock(*to)))
            .into_any_element(),
        Line::Translation { text, .. } => base
            .text_size(px(14.5 * sizes.zoom))
            .line_height(px(22.0 * sizes.zoom))
            .text_color(faint)
            .whitespace_nowrap()
            .child(text.trim_end().to_owned())
            .into_any_element(),
        Line::Heading { speaker, start } => {
            let (speaker, shown, hue) = {
                let t = app.read(cx).shared.read();
                (*speaker, name(&t, *speaker), t.speakers.behind(*speaker))
            };
            let app = app.clone();
            base.flex()
                .items_center()
                .gap(theme::space(2.))
                .pt(px(10.0 * sizes.zoom))
                .text_size(px(14.0 * sizes.zoom))
                .cursor_pointer()
                .child(label(shown, speaker_colour(hue, cx), sizes.zoom, cx))
                .child(div().text_color(faint).child(clock(*start)))
                .on_click(move |_, _, cx| app.update(cx, |_, cx| cx.emit(Event::Who(speaker))))
                .into_any_element()
        }
        Line::Words { words, pieces, .. } => {
            let mut last = None;
            let names = words.iter().filter(|_| sizes.names > 0.0).filter_map(|w| {
                let turn = std::mem::replace(&mut last, w.speaker) != w.speaker;
                w.speaker.filter(|_| turn).map(|s| (w.x, s))
            });
            let names: Vec<_> = names.collect();
            let ends: Vec<f32> = names.iter().skip(1).map(|n| n.0).chain([key.style.width]).collect();
            let names = names.into_iter().zip(ends).map(|((x, speaker), end)| {
                let (shown, hue) = {
                    let t = app.read(cx).shared.read();
                    (name(&t, speaker), t.speakers.behind(speaker))
                };
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(sizes.strip))
                    .text_size(px(12.0 * sizes.zoom))
                    .line_height(px(sizes.names))
                    .text_color(speaker_colour(hue, cx))
                    .max_w(px(end - x - 4.0)) // short of the next name
                    .truncate()
                    .when(theme::look(cx).ui.speaker_label == Label::Pill, |d| {
                        d.px(px(5.0 * sizes.zoom)).rounded_full().bg(speaker_colour(hue, cx).opacity(0.15))
                    })
                    .when(theme::look(cx).ui.speaker_label == Label::Bar, |d| {
                        d.pl(px(5.0 * sizes.zoom)).border_l_2().border_color(speaker_colour(hue, cx))
                    })
                    .child(shown)
                    .into_any_element()
            });
            let names: Vec<AnyElement> = names.collect();
            let strip = (sizes.strip > 0.0).then(|| waveform(app, words, pieces, key.style.width, sizes.strip, cx));
            let top = sizes.strip + sizes.names;
            let words: Vec<AnyElement> =
                words.iter().enumerate().map(|(i, w)| draw_word(app, i, w, top, key.style.size, sizes, cx)).collect();
            base.children(strip).children(names).children(words).into_any_element()
        }
    }
}

/// A speaker's name over their words, as the skin has it.
fn label(name: String, colour: Hsla, zoom: f32, cx: &App) -> Div {
    let name = div().font_weight(FontWeight::SEMIBOLD).text_color(colour).child(name);
    match theme::look(cx).ui.speaker_label {
        Label::Name => name,
        Label::Pill => name.px(px(8.0 * zoom)).rounded_full().bg(colour.opacity(0.15)),
        Label::Bar => {
            let bar = div().w(px(3.)).h(px(14.0 * zoom)).rounded_full().bg(colour);
            div().flex().items_center().gap(px(7.0 * zoom)).child(bar).child(name)
        }
    }
}

fn draw_word(
    app: &Entity<Document>,
    index: usize,
    w: &Placed,
    top: f32,
    size: f32,
    sizes: Sizes,
    cx: &mut App,
) -> AnyElement {
    let (position, playable, selected, hue) = {
        let this = app.read(cx);
        let selected = this.selection.is_some_and(|s| w.start >= s.span().0 && w.end <= s.span().1);
        let hue = w.speaker.filter(|_| w.guess).map(|s| this.shared.read().speakers.behind(s));
        (this.position, this.player.is_some(), selected, hue)
    };
    let span = (w.start, w.end);
    let (press, drag, click) = (app.clone(), app.clone(), app.clone());
    let pickable = !w.tentative && w.speaker.is_some();
    div()
        .id(("word", index))
        .absolute()
        .left(px(w.x))
        .top(px(top + sizes.row() * f32::from(w.lane)))
        .h(px(sizes.row()))
        .line_height(px(sizes.row()))
        .text_size(px(size * w.scale))
        .whitespace_nowrap()
        .when(w.tentative, |d| d.text_color(cx.theme().muted_foreground))
        // a guessed speaker is dotted until the sentence is committed
        .when_some(hue, |d, hue| d.border_b_1().border_dashed().border_color(speaker_colour(hue, cx)))
        .when(playable && position > 0.0 && (w.start..w.end).contains(&position), |d| {
            d.bg(cx.theme().selection).rounded(theme::corner(3.))
        })
        .when(selected, |d| d.bg(cx.theme().accent))
        .when(pickable, |d| {
            d.on_mouse_down(MouseButton::Left, move |e, _, cx| {
                press.update(cx, |this, cx| {
                    match &mut this.selection {
                        Some(s) if e.modifiers.shift => s.head = span,
                        _ => this.selection = None,
                    }
                    this.pressed = Some(span);
                    cx.notify();
                })
            })
            .on_mouse_move(move |e, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    drag.update(cx, |this, cx| {
                        if let Some(anchor) = this.pressed.filter(|&a| a != span || this.selection.is_some()) {
                            this.selection = Some(Selection { anchor, head: span });
                            cx.notify();
                        }
                    });
                }
            })
        })
        .when(playable || pickable, |d| {
            d.cursor_pointer().on_click(move |e, _, cx| {
                click.update(cx, |this, cx| {
                    if e.modifiers().shift && this.selection.is_none() {
                        this.selection = Some(Selection { anchor: this.last_word.unwrap_or(span), head: span });
                        cx.notify();
                    } else if this.selection.is_none() {
                        this.last_word = Some(span);
                        this.seek(span.0, cx);
                    }
                })
            })
        })
        .child(w.text.clone())
        .into_any_element()
}

/// The sound of a line, stretched as its words are, with what is skipped shaded and folded pauses marked.
fn waveform(
    app: &Entity<Document>,
    words: &[Placed],
    pieces: &[Piece],
    width: f32,
    height: f32,
    cx: &mut App,
) -> AnyElement {
    let this = app.read(cx);
    let (shared, position, playable) = (this.shared.clone(), this.position, this.player.is_some());
    let cuts = if settings::get(cx).skip_pauses { this.cuts.clone() } else { Rc::default() };
    let hues: Vec<(f64, usize)> = {
        let t = shared.read();
        words.iter().filter_map(|w| Some((w.start, t.speakers.behind(w.speaker?)))).collect()
    };
    let wave = theme::look(cx).ui.wave;
    let plain = cx.theme().muted_foreground.opacity(0.6);
    let hues: Vec<(f64, Hsla)> = hues.into_iter().map(|(t, s)| (t, speaker_colour(s, cx))).collect();
    let (shade, head) = (cx.theme().foreground.opacity(0.08), cx.theme().foreground);
    let line = Line::Words { words: vec![], pieces: pieces.to_vec(), lanes: 1, paragraph_end: false };
    let seeker = (app.clone(), line.clone());
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let t = shared.read();
            let at = |x: f32, w: f32, h: f32| {
                let y = bounds.origin.y + (bounds.size.height - px(h)) / 2.;
                Bounds::new(point(bounds.origin.x + px(x), y), size(px(w), px(h)))
            };
            let Line::Words { pieces, .. } = &line else { return };
            let mut shades: Vec<Hsla> = vec![];
            for p in pieces {
                if p.rest {
                    window.paint_quad(fill_quad(at(p.x.0 + 5.0, 1.5, height * 0.5), plain));
                    window.paint_quad(fill_quad(at(p.x.0 + 10.0, 1.5, height * 0.5), plain));
                    continue;
                }
                let per_pixel = (p.t.1 - p.t.0) / f64::from((p.x.1 - p.x.0).max(0.1));
                let first = cuts.partition_point(|c| c.1 <= p.t.0);
                for c in cuts[first..].iter().take_while(|c| c.0 < p.t.1) {
                    let x0 = p.x.0 + ((c.0.max(p.t.0) - p.t.0) / per_pixel) as f32;
                    let x1 = p.x.0 + ((c.1.min(p.t.1) - p.t.0) / per_pixel) as f32;
                    window.paint_quad(fill_quad(at(x0, x1 - x0, height), shade));
                }
                let step = if wave == Wave::Solid { 2.0 } else { 3.0 };
                let mut x = (p.x.0 / step).ceil() * step;
                let mut tops = vec![];
                while x < p.x.1 {
                    let from = p.t.0 + f64::from(x - p.x.0) * per_pixel;
                    let loud = t.loudness.peak(from, from + f64::from(step) * per_pixel);
                    let hue = hues[..hues.partition_point(|h| h.0 <= from + 0.01)].last().map_or(plain, |h| h.1);
                    match wave {
                        Wave::Line => {
                            let i = shades.iter().position(|s| *s == hue).unwrap_or_else(|| {
                                shades.push(hue);
                                shades.len() - 1
                            });
                            tops.push((bounds.origin.x + px(x), px((height * loud).max(1.0)), Some(i)));
                        }
                        _ => window.paint_quad(fill_quad(at(x, 2.0, (height * loud).max(1.0)), hue)),
                    }
                    x += step;
                }
                trace(window, bounds, &tops, px(step), |i| i.map_or(plain, |i| shades[i]));
            }
            if let Some(x) = line.x_at(position).filter(|_| playable) {
                window.paint_quad(fill_quad(at(x, 1.5, height), head));
            }
        },
    )
    .w(px(width))
    .h(px(height))
    .map(|strip| {
        let (app, line) = seeker;
        let origin = Rc::new(std::cell::Cell::new(px(0.)));
        let seen = origin.clone();
        div()
            .id("strip")
            .absolute()
            .top_0()
            .left_0()
            .child(canvas(move |b, _, _| seen.set(b.origin.x), |_, _, _, _| {}).absolute().size_full())
            .child(strip)
            .when(playable, |d| {
                d.cursor_pointer().on_click(move |e, _, cx| {
                    if let Some(t) = line.time_at(f32::from(e.position().x - origin.get())) {
                        app.update(cx, |this, cx| this.seek(t, cx));
                    }
                })
            })
    })
    .into_any_element()
}

pub fn fill_quad(bounds: Bounds<Pixels>, colour: Hsla) -> PaintQuad {
    gpui_kit::fill(bounds, colour)
}
