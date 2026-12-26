//! 카드를 누르면 아래에 열리는 버즈 설정·정보와 프로그램 옵션

use super::icons::{self, icon};
use super::parts::{
    self, Click, Look, Palette, button, icon_button, labeled, panel, switch, tile, tip,
};
use super::{Page, Tab, View};
use crate::app::{COLORS, MenuAction, Message, Row};
use crate::history::{self, Day};
use crate::news;
use crate::settings::{self, Control, LINES, Line, MIC_LINE, Values};
use crate::shortcuts::{self, Action};
use crate::store::Alert;
use crate::tray;
use crate::update::{self, Update};
use gpui_kit::base::input::{Input, InputEvent, InputState};
use gpui_kit::base::slider::{
    Slider, SliderEvent, SliderIndicator, SliderState, SliderThumb, SliderTrack,
};
use gpui_kit::*;

const LINE: f32 = 54.;
const OPTION: f32 = 58.;
/// 탭의 이름과 그림
const TABS: [(Tab, &str, &str); 7] = [
    (Tab::Sound, "소리", "volume-2"),
    (Tab::Noise, "소음", "audio-lines"),
    (Tab::Touch, "터치", "hand"),
    (Tab::Power, "전원", "power"),
    (Tab::Buds, "버즈", "headphones"),
    (Tab::History, "기록", "chart-column"),
    (Tab::Facts, "정보", "info"),
];
/// 그래프에 보이는 날 수와 막대가 서는 높이
const DAYS: usize = 14;
const CHART: f32 = 178.;

/// 옵션의 쪽
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Options {
    General,
    Alerts,
    Keys,
    Games,
}

/// 탭에 나오는 설정(`LINES`의 자리)
fn lines_of(tab: Tab) -> std::ops::Range<usize> {
    match tab {
        Tab::Sound => 0..4,
        Tab::Noise => 4..9,
        Tab::Power => 9..13,
        Tab::Touch => 13..15,
        Tab::Buds | Tab::History | Tab::Facts => 0..0,
    }
}

/// 이름을 고치는 중인 버즈
pub(super) struct Renaming {
    pub usb_id: String,
    input: Entity<InputState>,
    _subscription: Subscription,
}

/// 열려 있는 버즈의 슬라이더 하나
pub(super) struct Level {
    /// `LINES`에서의 자리
    line: usize,
    state: Entity<SliderState>,
    /// 끄는 동안에는 버즈가 알려 온 값으로 되돌리지 않는다
    held: bool,
    _subscription: Subscription,
}

impl View {
    /// 버즈를 열 때 슬라이더를 만들고, 값이 바뀌면 따라가게 한다.
    pub(super) fn prepare_levels(
        &mut self,
        usb_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.levels.clear();
        for (at, line) in LINES.iter().enumerate() {
            let Control::Slider(low, high, step) = line.control else {
                continue;
            };
            let state = cx.new(|_| {
                SliderState::new()
                    .min(low.into())
                    .max(high.into())
                    .step(step.into())
            });
            let id = usb_id.to_owned();
            let subscription = cx.subscribe(&state, move |this, _, event, cx| {
                let (value, done) = match event {
                    SliderEvent::Change(value) => (value, false),
                    SliderEvent::Release(value) => (value, true),
                };
                if let Some(level) = this.levels.iter_mut().find(|l| l.line == at) {
                    level.held = !done;
                }
                // 끄는 동안 계속 보내면 무선이 밀리므로 놓았을 때 한 번만 보낸다
                if done {
                    this.edit(&id, &LINES[at], 0, value.end().round() as u8, cx);
                }
                cx.notify();
            });
            self.levels.push(Level {
                line: at,
                state,
                held: false,
                _subscription: subscription,
            });
        }
        self.follow_levels(usb_id, window, cx);
    }

    pub(super) fn follow_levels(
        &mut self,
        usb_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let values = self.battery.read(cx).values(usb_id);
        for level in self.levels.iter().filter(|l| !l.held) {
            if let Some(value) = LINES[level.line].part(&values, 0) {
                let value = f32::from(value);
                if level.state.read(cx).value().end() != value {
                    level
                        .state
                        .update(cx, |state, cx| state.set_value(value, window, cx));
                }
            }
        }
    }

    pub(super) fn edit(
        &self,
        usb_id: &str,
        line: &Line,
        offset: usize,
        to: u8,
        cx: &mut Context<Self>,
    ) {
        self.battery.update(cx, |battery, cx| {
            if let Some(value) = line.edited(&battery.values(usb_id), offset, to) {
                battery.change(usb_id, line.id, value, cx);
            }
        });
    }

    pub(super) fn start_renaming(
        &mut self,
        row: &Row,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(row.name.clone())
                .placeholder(row.original.clone())
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let subscription = cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.finish_renaming(cx),
            _ => {}
        });
        window.activate_window();
        self.renaming = Some(Renaming {
            usb_id: row.usb_id.clone(),
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub(super) fn finish_renaming(&mut self, cx: &mut Context<Self>) {
        if let Some(Renaming { usb_id, input, .. }) = self.renaming.take() {
            let name = input.read(cx).value();
            self.battery
                .update(cx, |battery, cx| battery.rename(&usb_id, &name, cx));
            cx.notify();
        }
    }

    pub(super) fn draw_device(
        &self,
        row: &Row,
        tab: Tab,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let items = TABS.map(|(which, name, picture)| {
            let id = row.usb_id.clone();
            let click = cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.go(Page::Device(id.clone(), which), window, cx);
            });
            (picture, name, Box::new(click) as parts::Click)
        });
        let at = TABS.iter().position(|t| t.0 == tab).unwrap_or(0);
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(self.draw_tab(row, tab, colors, cx));
        panel(colors)
            .occlude()
            .on_mouse_down(MouseButton::Right, self.right_click(Some(&row.usb_id), cx))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(10.))
            .child(parts::tabs("tabs", at, items.into(), colors))
            .child(parts::enter(("tab", at), body))
    }

    fn draw_tab(
        &self,
        row: &Row,
        tab: Tab,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let range = lines_of(tab);
        if self.opening.is_some() {
            return list("opening", bones(range.len().clamp(2, 5), colors), colors)
                .into_any_element();
        }
        let values = self.battery.read(cx).values(&row.usb_id);
        let unread = !values.keys().any(|id| *id != settings::WINDOWS_VOLUME);
        // 연결돼 있으면 곧 읽히므로 자리만 보여 주고, 아니면 연결하라고 알린다
        let coming = row.linked || row.waiting;
        let note = || {
            let text = "이 버즈를 한 번 연결하면 설정이 나타납니다.";
            div()
                .p(px(10.))
                .text_color(rgb(colors.muted))
                .child(labeled("link-2-off", text, colors.muted))
        };
        match tab {
            Tab::Facts => {
                let lines = row.details.iter().map(|(label, value)| {
                    let value = div().flex_1().min_w_0().text_right().child(value.clone());
                    setting(label, colors)
                        .py(px(8.))
                        .line_height(px(21.))
                        .child(value)
                });
                list("facts", lines, colors).into_any_element()
            }
            Tab::History => self.draw_history(row, colors, cx).into_any_element(),
            Tab::Buds => {
                let note = div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(rgb(colors.muted))
                    .child("Windows 소리 장치 이름도 같이 바뀜")
                    .into_any_element();
                let lines = vec![
                    named(
                        tile(icon(icons::of("이름"), 18., colors.accent), colors),
                        "이름",
                        Some(note),
                    )
                    .child(self.draw_name(row, colors, cx)),
                    self.draw_original(row, colors, cx),
                    self.draw_colors(row, colors, cx),
                ];
                list("buds", lines, colors).into_any_element()
            }
            Tab::Sound | Tab::Noise | Tab::Power | Tab::Touch if unread => {
                let mut lines = Vec::new();
                if tab == Tab::Sound && values.contains_key(&settings::WINDOWS_VOLUME) {
                    lines.push(self.draw_line(1, &LINES[1], row, &values, colors, cx));
                }
                if coming {
                    lines.extend(bones(range.len() - lines.len(), colors));
                    return list("reading", lines, colors).into_any_element();
                }
                let known = (!lines.is_empty()).then(|| list("unread", lines, colors));
                div().children(known).child(note()).into_any_element()
            }
            Tab::Touch => {
                let sides = [("왼쪽", 0), ("오른쪽", 1)].map(|(name, side)| {
                    let click = cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.side = side;
                        this.choosing = None;
                        cx.notify();
                    });
                    ("headphones", name, Box::new(click) as parts::Click)
                });
                let lines = self.draw_touch(row, self.side, &values, colors, cx);
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(parts::tabs("sides", self.side.into(), sides.into(), colors))
                    .child(list(("touch", usize::from(self.side)), lines, colors))
                    .into_any_element()
            }
            Tab::Sound | Tab::Noise | Tab::Power => {
                let mut lines = Vec::new();
                for at in range {
                    lines.push(self.draw_line(at, &LINES[at], row, &values, colors, cx));
                    if LINES[at].id == settings::WINDOWS_VOLUME {
                        let mic = self.draw_line(usize::MAX, &MIC_LINE, row, &values, colors, cx);
                        lines.push(mic);
                    }
                }
                list("settings", lines, colors).into_any_element()
            }
        }
    }

    /// 바꾸기로 했지만 아직 쓰지 못한 설정이면 이름 아래에 붙는 말
    fn draw_unwritten(&self, row: &Row, id: u8, colors: &Palette, cx: &App) -> Option<AnyElement> {
        let refused = self.battery.read(cx).unwritten(&row.usb_id, id)?;
        let color = colors.muted;
        let drawn = if refused {
            labeled("triangle-alert", "바꾸지 못함", colors.low)
        } else if row.linked {
            parts::busy("바꾸는 중", 13., color, cx)
        } else {
            labeled("hourglass", "연결되면 바뀜", color)
        };
        let small = drawn.text_size(px(12.)).line_height(px(16.));
        Some(small.text_color(rgb(color)).into_any_element())
    }

    /// 이름을 지우면 돌아가는 제품 이름
    fn draw_original(&self, row: &Row, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let shown = div()
            .min_w_0()
            .truncate()
            .text_color(rgb(colors.muted))
            .child(row.original.clone());
        let id = row.usb_id.clone();
        let choose = (row.name != row.original).then(|| {
            button("original", "이 이름 쓰기", Look::Outline, colors).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.renaming = None;
                    this.battery
                        .update(cx, |battery, cx| battery.rename(&id, "", cx));
                    cx.notify();
                },
            ))
        });
        setting("기본 이름", colors).child(shown).children(choose)
    }

    fn draw_name(&self, row: &Row, colors: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let field = div()
            .id("name")
            .occlude()
            .w(px(250.))
            .h(px(32.))
            .px(px(9.))
            .flex()
            .items_center()
            .border_1()
            .rounded(px(7.));
        if let Some(renaming) = self.renaming.as_ref().filter(|r| r.usb_id == row.usb_id) {
            return field
                .border_color(rgb(colors.edge))
                .child(Input::new(&renaming.input));
        }
        let target = row.clone();
        field
            .border_color(rgb(colors.line))
            .cursor_text()
            .hover(|field| field.border_color(rgb(colors.edge)))
            .on_click(
                cx.listener(move |this, _, window, cx| this.start_renaming(&target, window, cx)),
            )
            .child(div().truncate().child(row.name.clone()))
    }

    fn draw_colors(&self, row: &Row, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let mut dots = setting("색", colors).gap(px(7.));
        for color in COLORS {
            let id = row.usb_id.clone();
            let edge = if color.id == row.color.id {
                colors.accent
            } else {
                colors.inset
            };
            // 고른 색은 바깥 고리로 나타낸다
            dots = dots.child(
                div()
                    .id(("color", usize::from(color.id)))
                    .occlude()
                    .flex_none()
                    .size(px(28.))
                    .p(px(2.))
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(edge))
                    .cursor_pointer()
                    .hover(|dot| dot.opacity(0.8))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.battery
                            .update(cx, |battery, cx| battery.recolor(&id, Some(color.id), cx));
                    }))
                    .child(
                        div()
                            .size_full()
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(colors.edge))
                            .bg(rgb(color.shades[1])),
                    ),
            );
        }
        let id = row.usb_id.clone();
        let auto = button("color auto", "자동", chosen(!row.color_chosen), colors);
        dots.child(auto.on_click(cx.listener(move |this, _, _, cx| {
            this.battery
                .update(cx, |battery, cx| battery.recolor(&id, None, cx));
        })))
    }

    fn draw_line(
        &self,
        at: usize,
        line: &'static Line,
        row: &Row,
        values: &Values,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let picture = icon(icons::of(line.label), 18., colors.accent);
        let state = self.draw_unwritten(row, line.id, colors, cx);
        let drawn = named(tile(picture, colors), line.label, state);
        let Some(now) = line.part(values, 0) else {
            let unread = div().text_color(rgb(colors.muted)).child("읽기 전");
            return drawn.child(unread);
        };
        let edit = |offset: usize, to: u8| {
            let id = row.usb_id.clone();
            cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                this.edit(&id, line, offset, to, cx);
            })
        };
        let key = |part: usize| ElementId::from(SharedString::from(format!("{at} {part}")));
        match &line.control {
            Control::Slider(..) => {
                let Some(level) = self.levels.iter().find(|l| l.line == at) else {
                    return drawn;
                };
                // 끄는 동안에는 손끝의 값을 보여 준다
                let held = level.state.read(cx).value().end().round() as u8;
                let shown = line
                    .edited(values, 0, held)
                    .and_then(|value| line.text(&Values::from([(line.id, value)])));
                drawn.child(draw_slider(&level.state, colors, cx)).child(
                    div()
                        .w(px(64.))
                        .flex_none()
                        .text_right()
                        .child(shown.unwrap_or_default()),
                )
            }
            Control::Switch(on) => {
                let to = if now == 0 { *on } else { 0 };
                // 켜고 끈 것은 스위치로 보이므로 "15분" 같은 값만 글자로 쓴다
                let text = line.text(values).filter(|t| t != "켬" && t != "끔");
                drawn
                    .children(text.map(|t| div().text_color(rgb(colors.muted)).child(t)))
                    .child(switch(key(0), now != 0, colors).on_click(edit(0, to)))
            }
            Control::Choice(choices) => {
                let mut group = group(colors);
                for (i, (name, value)) in choices.iter().enumerate() {
                    let one = choice(key(i), name, *value == now, colors);
                    group = group.child(one.on_click(edit(0, *value)));
                }
                let text = line
                    .text(values)
                    .filter(|_| icons::of_choice(choices[0].0).is_some());
                drawn
                    .children(text.map(|t| div().text_color(rgb(colors.muted)).child(t)))
                    .child(group)
            }
            Control::Several(names) => {
                let mut group = group(colors);
                for (i, name) in names.iter().enumerate() {
                    let on = line.part(values, i) == Some(1);
                    let one = choice(key(i), name, on, colors);
                    group = group.child(one.on_click(edit(i, u8::from(!on))));
                }
                let text = line.text(values).unwrap_or_default();
                drawn
                    .child(div().text_color(rgb(colors.muted)).child(text))
                    .child(group)
            }
            Control::Touch => drawn,
        }
    }

    /// 두드리는 방법마다 한 줄. 누르면 고를 수 있는 기능이 아래에 펼쳐진다.
    fn draw_touch(
        &self,
        row: &Row,
        side: u8,
        values: &Values,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let mut lines = Vec::new();
        for (name, tap) in settings::TAPS {
            let Some(now) = settings::touch_function(values, side, tap) else {
                continue;
            };
            let open = self.choosing == Some((side, tap));
            let choices: Vec<(u8, String)> = settings::touch_choices(tap).collect();
            let current = choices.iter().find(|c| c.0 == now).map(|c| c.1.clone());
            let (look, color) = if open {
                (Look::Primary, colors.on_accent)
            } else {
                (Look::Outline, colors.accent)
            };
            let current = current.unwrap_or_default();
            let arrow = if open { "▴" } else { "▾" };
            let picture = icons::of_choice(&current).unwrap_or("info");
            let label = labeled(picture, format!("{current} {arrow}"), color);
            let key = SharedString::from(format!("touch {side} {tap}"));
            let mark = match tap {
                7 => icon("timer", 18., colors.accent).into_any_element(),
                times => (times + 1).to_string().into_any_element(),
            };
            lines.push(named(tile(mark, colors), name, None).child(
                button(key, label, look, colors).on_click(cx.listener(move |this, _, _, cx| {
                    this.choosing = (!open).then_some((side, tap));
                    cx.notify();
                })),
            ));
            if !open {
                continue;
            }
            let mut list = div().flex().flex_wrap().gap(px(6.)).py(px(10.));
            for (function, name) in choices {
                let id = row.usb_id.clone();
                let (look, color) = if function == now {
                    (Look::Primary, colors.on_accent)
                } else {
                    (Look::Outline, colors.accent)
                };
                let picture = icons::of_choice(&name).unwrap_or("info");
                let name = labeled(picture, name, color);
                let key = SharedString::from(format!("function {function}"));
                list = list.child(button(key, name, look, colors).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.choosing = None;
                        this.battery.update(cx, |battery, cx| {
                            let values = battery.values(&id);
                            if let Some(value) =
                                settings::edited_touch(&values, side, tap, function)
                            {
                                battery.change(&id, settings::TOUCH, value, cx);
                            }
                        });
                        cx.notify();
                    },
                )));
            }
            lines.push(list);
        }
        lines
    }

    pub(super) fn draw_options(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let show = |options: Options| -> Click {
            Box::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.battery
                    .update(cx, |battery, cx| battery.record(None, cx));
                this.options = options;
                this.picking = None;
                // 새 키를 받을 수 있게
                this.focus.focus(window, cx);
                cx.notify();
            }))
        };
        let choices = vec![
            ("settings-2", "일반", show(Options::General)),
            ("bell", "알림", show(Options::Alerts)),
            ("keyboard", "단축키", show(Options::Keys)),
            ("gamepad-2", "게임", show(Options::Games)),
        ];
        let (at, lines) = match self.options {
            Options::General => (0, self.draw_general(colors, cx).into_any_element()),
            Options::Alerts => (1, self.draw_alerts(colors, cx).into_any_element()),
            Options::Keys => (2, self.draw_shortcuts(colors, cx).into_any_element()),
            Options::Games => (3, self.draw_games(colors, cx).into_any_element()),
        };
        let tabs = parts::tabs("options tabs", at, choices, colors);
        panel(colors)
            .h(px(OPTIONS_HEIGHT))
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(tabs)
            .child(lines)
    }

    /// 하는 일마다 정해 둔 키, 그 아래에 Stream Deck 플러그인
    fn draw_shortcuts(&self, colors: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let battery = self.battery.read(cx);
        let mut lines: Vec<Div> = Vec::new();
        for action in Action::ALL {
            let recording = battery.recording.as_ref().filter(|r| r.0 == action);
            let saved = battery.saved.shortcuts.get(action.key());
            let keys = saved.map(|key| shortcuts::names(key)).unwrap_or_default();
            let trouble = match recording {
                Some((_, why)) => why.clone(),
                None if battery.shortcuts.taken.contains(&action) => {
                    Some("Windows나 다른 프로그램이 쓰고 있어 멈춤".into())
                }
                None => None,
            };
            let trouble = trouble.map(|why| {
                labeled("triangle-alert", why, colors.low)
                    .text_size(px(13.))
                    .text_color(rgb(colors.low))
                    .into_any_element()
            });
            let mark = tile(icon(picture_of(action), 18., colors.accent), colors);
            let line = named(mark, action.label(), trouble);
            let id = |what: &str| SharedString::from(format!("{what} {}", action.key()));
            let start = cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.focus.focus(window, cx);
                this.battery
                    .update(cx, |battery, cx| battery.record(Some(action), cx));
            });
            lines.push(if recording.is_some() {
                let stop = cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.battery
                        .update(cx, |battery, cx| battery.record(None, cx));
                });
                line.child(div().text_color(rgb(colors.accent)).child("키를 누르세요"))
                    .child(button(id("stop"), "취소", Look::Outline, colors).on_click(stop))
            } else if keys.is_empty() {
                line.child(button(id("set"), "지정", Look::Outline, colors).on_click(start))
            } else {
                let clear = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.battery
                        .update(cx, |battery, cx| battery.forget_shortcut(action, cx));
                });
                let keys = keys.join(" + ");
                line.child(button(id("set"), keys, Look::Outline, colors).on_click(start))
                    .child(
                        icon_button(id("clear"), "x", "단축키 지우기", Look::Ghost, colors)
                            .on_click(clear),
                    )
            });
        }
        let linked = battery.deck_linked();
        let state = if linked {
            labeled("check", "플러그인이 연결됨", colors.muted)
        } else {
            div().child("단추에 배터리를 보이고 소음 제어 등을 바꿉니다")
        };
        let state = state.text_size(px(13.)).text_color(rgb(colors.muted));
        let mark = tile(icon("layout-grid", 18., colors.accent), colors);
        let deck = named(mark, "Stream Deck 플러그인", Some(state.into_any_element()));
        let get = (!linked).then(|| {
            button("deck", "받기", Look::Outline, colors)
                .on_click(|_, _, cx| cx.open_url(update::PLUGIN))
        });
        lines.push(deck.h(px(OPTION)).children(get));
        list("shortcuts", lines, colors)
    }

    fn draw_general(&self, colors: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let saved = &self.battery.read(cx).saved;
        let options = [
            (
                "arrow-left-right",
                "연결된 버즈로 소리 자동 전환",
                "버즈를 꺼내면 Windows 출력이 그 버즈로 바뀝니다",
                saved.auto_switch,
                MenuAction::AutoSwitch(!saved.auto_switch),
            ),
            (
                "download",
                "자동 업데이트",
                "새 버전을 받아 두고 다시 켤 때 바꿉니다",
                saved.auto_update,
                MenuAction::AutoUpdate(!saved.auto_update),
            ),
            (
                "pin",
                "항상 위에 표시",
                "다른 창에 가려지지 않습니다",
                saved.on_top,
                MenuAction::OnTop(!saved.on_top),
            ),
            (
                "rocket",
                "Windows 시작 시 실행",
                "PC를 켜면 함께 시작합니다",
                tray::autostarts(),
                MenuAction::Autostart(!tray::autostarts()),
            ),
        ];
        let messages = self.battery.read(cx).messages().clone();
        let version = self.draw_update(colors, cx);
        let lines = options.map(|(picture, label, about, on, action)| {
            let messages = messages.clone();
            option(picture, label, about, colors).child(switch(label, on, colors).on_click(
                move |_, _, _| {
                    let _ = messages.try_send(Message::Menu(action));
                },
            ))
        });
        list("general", lines.into_iter().chain([version]), colors)
    }

    /// 알림마다 한 줄. 배터리 부족만 켜고 끄는 대신 퍼센트를 고른다.
    fn draw_alerts(&self, colors: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let others = [
            (
                Alert::Switch,
                "arrow-left-right",
                "소리 자동 전환",
                "소리가 다른 버즈로 옮겨 가면",
            ),
            (
                Alert::Shortcut,
                "keyboard",
                "단축키 실행",
                "단축키로 바꾼 값이나 바꾸지 못한 까닭",
            ),
            (
                Alert::Deck,
                "layout-grid",
                "Stream Deck 실행",
                "단추로 바꾼 값이나 바꾸지 못한 까닭",
            ),
            (
                Alert::Game,
                "gamepad-2",
                "게임별 설정",
                "게임에 맞춰 바꾸거나 되돌리면",
            ),
            (
                Alert::Update,
                "download",
                "업데이트 준비",
                "새 버전을 받아 두어 다시 켜면 될 때",
            ),
        ];
        let saved = self.battery.read(cx).saved.clone();
        let messages = self.battery.read(cx).messages().clone();
        let full = saved.full_alert;
        let about = "케이스 안 버즈가 100%가 되면";
        let full = option("battery-charging", "충전 완료", about, colors).child(
            switch("full", full, colors).on_click(move |_, _, _| {
                let _ = messages.try_send(Message::Menu(MenuAction::FullAlert(!full)));
            }),
        );
        let mut lines = vec![full, self.draw_low_alert(colors, cx)];
        for (alert, picture, label, about) in others {
            let on = saved.alerts.on(alert);
            let flip = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.battery
                    .update(cx, |battery, cx| battery.set_alert(alert, !on, cx));
            });
            lines.push(
                option(picture, label, about, colors)
                    .child(switch(label, on, colors).on_click(flip)),
            );
        }
        list("alerts", lines, colors)
    }

    fn draw_low_alert(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let now = self.battery.read(cx).saved.low_alert;
        let mut group = group(colors);
        for (name, percent) in [("끔", 0), ("10%", 10), ("20%", 20), ("30%", 30)] {
            let one = choice(name.into(), name, percent == now, colors);
            group = group.child(one.on_click(cx.listener(move |this, _, _, cx| {
                this.battery
                    .update(cx, |battery, cx| battery.set_low_alert(percent, cx));
            })));
        }
        let about = "이만큼 남으면 한 번";
        option("battery-low", "배터리 부족", about, colors).child(group)
    }

    /// 날마다 양쪽이 시간당 몇 퍼센트씩 닳았는지
    fn draw_history(&self, row: &Row, colors: &Palette, cx: &App) -> Div {
        let history = self.battery.read(cx).history(&row.usb_id);
        let days = history.map(|h| h.days(DAYS)).unwrap_or_default();
        let rates = history.and_then(history::History::rates);
        let muted = || div().text_size(px(13.)).text_color(rgb(colors.muted));
        let (title, about) = match rates {
            Some(rates) => (
                history::verdict(rates),
                format!("시간당 왼쪽 {:.1}%, 오른쪽 {:.1}%", rates[0], rates[1]),
            ),
            None => (
                "소모를 기록하는 중".into(),
                "양쪽을 두 시간 넘게 쓰면 어느 쪽이 빨리 닳는지 나옵니다".into(),
            ),
        };
        let key = |name: &'static str, color: u32| {
            muted()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().size(px(10.)).rounded(px(3.)).bg(rgb(color)))
                .child(name)
        };
        let head = div()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(14.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_height(px(21.))
                    .child(div().font_weight(FontWeight::MEDIUM).child(title))
                    .child(muted().child(about)),
            )
            .child(key("왼쪽", colors.accent))
            .child(key("오른쪽", colors.edge));
        let page = div().flex().flex_col().gap(px(16.)).pt(px(4.)).child(head);
        if days.is_empty() {
            let text = "하루에 30분 넘게 쓴 날부터 여기에 그래프가 쌓입니다.";
            return page.child(
                muted()
                    .h(px(CHART))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(labeled("chart-column", text, colors.muted)),
            );
        }
        let most = days.iter().flat_map(Day::rates).flatten();
        // 눈금 넷이 딱 떨어지게
        let top = (most.fold(4., f64::max) / 4.).ceil() * 4.;
        let grid = (0..=4).map(|step| {
            let at = f64::from(step) / 4.;
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(CHART * (1. - at as f32) - 8.))
                .h(px(16.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(rgb(colors.muted))
                .child(
                    div()
                        .w(px(34.))
                        .text_right()
                        .child(format!("{:.0}%", top * at)),
                )
                .child(div().flex_1().h(px(1.)).bg(rgb(colors.line)))
        });
        let bars = days.iter().map(|day| draw_day(day, top, colors));
        page.child(
            div()
                .relative()
                .h(px(CHART + 24.))
                .mx(px(8.))
                .children(grid)
                .child(
                    div()
                        .absolute()
                        .left(px(42.))
                        .right_0()
                        .top_0()
                        .bottom_0()
                        .flex()
                        .children(bars),
                ),
        )
    }

    /// 지금 버전과 업데이트 단추
    fn draw_update(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let battery = self.battery.read(cx);
        let color = colors.muted;
        let (state, action) = match &battery.update {
            Update::Idle => (div().child("업데이트를 아직 확인하지 않음"), Some("확인")),
            Update::Checking => (parts::busy("업데이트 확인 중", 13., color, cx), None),
            Update::Latest => (labeled("check", "최신 버전입니다", color), Some("확인")),
            Update::Available(release) => {
                let text = format!("새 버전 {}이 있습니다", release.version);
                (labeled("download", text, colors.accent), Some("업데이트"))
            }
            Update::Installing(version) => {
                let text = format!("{version} 받는 중");
                (parts::busy(text, 13., color, cx), None)
            }
            Update::Ready(version) => {
                let text = format!("다시 켜면 {version}으로 바뀝니다");
                (labeled("check", text, colors.accent), Some("다시 켜기"))
            }
            Update::Failed(why) => {
                let why = labeled("triangle-alert", why.clone(), colors.low);
                (why, Some("다시 시도"))
            }
        };
        let text = div()
            .flex_1()
            .min_w_0()
            .line_height(px(21.))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("버전 {}", update::VERSION)),
            )
            .child(state.text_size(px(13.)).text_color(rgb(color)));
        let news = (!news::of(update::VERSION).is_empty()).then(|| {
            button("changes", "변경사항", Look::Ghost, colors).on_click(cx.listener(
                |this, _, _, cx| {
                    this.battery
                        .update(cx, |battery, cx| battery.show_news(true, cx));
                },
            ))
        });
        let messages = battery.messages().clone();
        let next = action.map(|label| {
            let look = match battery.update {
                Update::Available(_) | Update::Ready(_) => Look::Primary,
                _ => Look::Outline,
            };
            button("update", label, look, colors).on_click(move |_, _, _| {
                let _ = messages.try_send(Message::UpdateNow);
            })
        });
        div()
            .h(px(OPTION))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(tile(icon("info", 18., colors.accent), colors))
            .child(text)
            .children(news)
            .children(next)
    }
}

/// 어느 쪽을 봐도 같은 높이. 일곱 줄인 알림이 가장 길다.
pub(super) const OPTIONS_HEIGHT: f32 = 42. + 8. + OPTION * 7. + 20. + 2.;

/// 그림, 이름과 설명이 있는 옵션 한 줄
fn option(
    picture: &'static str,
    label: &'static str,
    about: &'static str,
    colors: &Palette,
) -> Div {
    let text = div()
        .flex_1()
        .line_height(px(21.))
        .child(div().font_weight(FontWeight::MEDIUM).child(label))
        .child(
            div()
                .text_size(px(13.))
                .text_color(rgb(colors.muted))
                .child(about),
        );
    div()
        .h(px(OPTION))
        .flex()
        .items_center()
        .gap(px(10.))
        .child(tile(icon(picture, 18., colors.accent), colors))
        .child(text)
}

/// 하루의 두 막대. 마우스를 올리면 정확한 값이 나온다.
fn draw_day(day: &Day, top: f64, colors: &Palette) -> Stateful<Div> {
    let (month, date) = (day.date / 100 % 100, day.date % 100);
    let rates = day.rates();
    let bars = rates
        .into_iter()
        .zip([colors.accent, colors.edge])
        .map(|(rate, color)| {
            let height = rate.map_or(0., |rate| rate / top) as f32 * CHART;
            div()
                .w(px(12.))
                .h(px(height))
                .rounded_t(px(4.))
                .bg(rgb(color))
        });
    let side = |name: &str, rate: Option<f64>| match rate {
        Some(rate) => format!("{name} 시간당 {rate:.1}%"),
        None => format!("{name} 기록 부족"),
    };
    let text = format!(
        "{month}월 {date}일: {}, {}",
        side("왼쪽", rates[0]),
        side("오른쪽", rates[1])
    );
    let raised = colors.raised;
    div()
        .id(("day", day.date as usize))
        .flex_1()
        .min_w_0()
        .max_w(px(72.))
        .h_full()
        .rounded(px(6.))
        .hover(move |day| day.bg(rgba((raised << 8) | 0x60)))
        .tooltip(tip(text, colors))
        .child(
            div()
                .h(px(CHART))
                .flex()
                .items_end()
                .justify_center()
                .gap(px(2.))
                .children(bars),
        )
        .child(
            div()
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(rgb(colors.muted))
                .child(format!("{month}/{date}")),
        )
}

fn picture_of(action: Action) -> &'static str {
    match action {
        Action::Window => "monitor",
        Action::Output => "arrow-left-right",
        Action::Noise => "audio-lines",
        Action::Mic => "mic-off",
        Action::VolumeUp => "volume-2",
        Action::VolumeDown => "volume-1",
    }
}

/// 여럿 가운데 고르는 단추. 그림이 있으면 그림으로, 이름은 마우스를 올리면 나온다.
pub(super) fn choice(
    id: ElementId,
    name: &'static str,
    on: bool,
    colors: &Palette,
) -> Stateful<Div> {
    match icons::of_choice(name) {
        Some(picture) => icon_button(id, picture, name, chosen(on), colors).w(px(42.)),
        None => button(id, name, chosen(on), colors),
    }
    .h(px(28.))
}

pub(super) fn chosen(on: bool) -> Look {
    if on { Look::Primary } else { Look::Ghost }
}

/// 줄들을 담은 상자. 길면 이 상자 안에서만 스크롤된다.
pub(super) fn list(
    id: impl Into<ElementId>,
    lines: impl IntoIterator<Item = Div>,
    colors: &Palette,
) -> Stateful<Div> {
    boxed(lines, colors)
        .id(id)
        .max_h_full()
        .min_h_0()
        .overflow_y_scroll()
}

/// 설정을 읽는 동안 보이는 빈 줄
fn bones(count: usize, colors: &Palette) -> Vec<Div> {
    let line = |i: usize| {
        let bone =
            |part: &'static str, width, height| parts::bone((part, i), px(width), height, colors);
        div()
            .h(px(LINE))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(bone("mark", 32., 32.))
            .child(bone("name", 120., 14.))
            .child(div().flex_1())
            .child(bone("value", 180., 14.))
    };
    (0..count).map(line).collect()
}

/// 줄 사이마다 선을 긋는다.
fn boxed(lines: impl IntoIterator<Item = Div>, colors: &Palette) -> Div {
    let mut inside = div().px(px(8.));
    for (i, line) in lines.into_iter().enumerate() {
        inside = inside.child(if i == 0 {
            line
        } else {
            line.border_t_1().border_color(rgb(colors.line))
        });
    }
    inside
}

/// 이름은 왼쪽, 고치는 것은 오른쪽에 붙는 한 줄
fn setting(label: &str, colors: &Palette) -> Div {
    let picture = icon(icons::of(label), 18., colors.accent);
    named(tile(picture, colors), label, None)
}

fn named(mark: Div, label: &str, state: Option<AnyElement>) -> Div {
    let name = div()
        .flex_1()
        .whitespace_nowrap()
        .font_weight(FontWeight::MEDIUM)
        .child(label.to_owned())
        .children(state);
    div()
        .min_h(px(LINE))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(10.))
        .child(mark)
        .child(name)
}

/// 하나의 틀 안에 나란히 놓인 단추들
pub(super) fn group(colors: &Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(9.))
        .bg(rgb(colors.inset))
}

fn draw_slider(state: &Entity<SliderState>, colors: &Palette, cx: &App) -> Slider {
    let at = state.read(cx).percentage().end;
    let thumb = SliderThumb::new(state)
        .absolute()
        .top(px(-5.5))
        .left(relative(at))
        .ml(px(-8.))
        .size(px(16.))
        .rounded_full()
        .bg(rgb(colors.accent))
        .cursor_pointer();
    let filled = div()
        .absolute()
        .left_0()
        .h_full()
        .w(relative(at))
        .rounded_full()
        .bg(rgb(colors.accent));
    Slider::new(state).w(px(210.)).flex_none().px(px(8.)).child(
        SliderTrack::new(state)
            .occlude()
            .flex()
            .items_center()
            .w_full()
            .h(px(28.))
            .cursor_pointer()
            .child(
                SliderIndicator::new(state)
                    .relative()
                    .w_full()
                    .h(px(5.))
                    .rounded_full()
                    .bg(rgb(colors.track))
                    .child(filled)
                    .child(thumb),
            ),
    )
}
