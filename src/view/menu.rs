//! 오른쪽 클릭 메뉴. 버즈 위에서는 그 버즈의 메뉴, 빈 곳에서는 프로그램 메뉴가 뜬다.

use super::icons::{self, icon};
use super::parts::{Look, Palette, icon_button};
use super::{Page, Tab, View};
use crate::app::{MenuAction, Message, Row};
use crate::settings::{self, Control, LINES, MIC_LINE};
use gpui_kit::*;
use std::time::Duration;

const WIDTH: f32 = 272.;
const ITEM: f32 = 36.;
const RULE: f32 = 9.;
const EDGE: f32 = 6.;

pub(super) struct Menu {
    at: Point<Pixels>,
    /// 버즈의 메뉴면 그 동글
    usb_id: Option<String>,
}

impl Menu {
    pub(super) fn is_for(&self, usb_id: &str) -> bool {
        self.usb_id.as_deref() == Some(usb_id)
    }
}

type Click = Box<dyn Fn(&mut View, &mut Window, &mut Context<View>)>;

enum Entry {
    Item(&'static str, &'static str, Click),
    /// 켜져 있으면 오른쪽에 체크가 붙는다
    Check(&'static str, &'static str, bool, Click),
    /// 소음 제어처럼 한 줄에서 바로 고르는 것
    Noise(u8),
    Rule,
}

fn go(page: Page) -> Click {
    Box::new(move |view, window, cx| view.go(page.clone(), window, cx))
}

fn send(action: MenuAction) -> Click {
    Box::new(move |view, _, cx| {
        let _ = view
            .battery
            .read(cx)
            .messages()
            .try_send(Message::Menu(action));
    })
}

impl View {
    pub(super) fn open_menu(
        &mut self,
        at: Point<Pixels>,
        usb_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_renaming(cx);
        let menu = Menu { at, usb_id };
        // 버즈가 하나도 없는 작은 창에는 들어가지 않으므로 Windows 메뉴를 쓴다
        if height(&self.entries(&menu, cx)) > window.viewport_size().height {
            let messages = self.battery.read(cx).messages();
            let _ = messages.try_send(Message::WindowMenu);
            return;
        }
        self.focus.focus(window, cx);
        self.menu = Some(menu);
        cx.notify();
    }

    fn entries(&self, menu: &Menu, cx: &App) -> Vec<Entry> {
        use Entry::{Check, Item, Noise, Rule};
        let battery = self.battery.read(cx);
        let many = battery.rows.len() > 1;
        if let Some(id) = &menu.usb_id {
            let Some(row) = battery.rows.iter().find(|r| r.usb_id == *id) else {
                return Vec::new();
            };
            let device = |tab| go(Page::Device(id.clone(), tab));
            let rename = {
                let row: Row = row.clone();
                Box::new(
                    move |view: &mut View, window: &mut Window, cx: &mut Context<View>| {
                        let page = Page::Device(row.usb_id.clone(), Tab::Buds);
                        view.go(page, window, cx);
                        view.start_renaming(&row, window, cx);
                    },
                )
            };
            let mut entries = vec![
                Item("settings-2", "설정 열기", device(Tab::Sound)),
                Item("info", "자세한 정보", device(Tab::Facts)),
                Item("pencil", "이름 바꾸기", rename),
            ];
            let values = battery.values(id);
            let noise = LINES
                .iter()
                .find(|l| matches!(l.control, Control::Choice(_)) && l.id == settings::NOISE);
            if let Some(now) = noise.and_then(|line| line.part(&values, 0)) {
                entries.extend([Rule, Noise(now)]);
            }
            if let Some(now) = MIC_LINE.part(&values, 0) {
                let id = id.clone();
                let flip = Box::new(
                    move |view: &mut View, _: &mut Window, cx: &mut Context<View>| {
                        view.edit(&id, &MIC_LINE, 0, u8::from(now == 0), cx);
                    },
                );
                entries.push(Check("mic-off", MIC_LINE.label, now != 0, flip));
            }
            if many {
                let sync = go(Page::Sync(id.clone()));
                entries.extend([Rule, Item("copy", "다른 버즈도 이 설정으로", sync)]);
            }
            return entries;
        }
        let saved = &battery.saved;
        let (switch, top, mini) = (saved.auto_switch, saved.on_top, saved.mini);
        vec![
            Item("settings-2", "옵션", go(Page::Options)),
            Rule,
            Check(
                "arrow-left-right",
                "소리 자동 전환",
                switch,
                send(MenuAction::AutoSwitch(!switch)),
            ),
            Check("pin", "항상 위에 표시", top, send(MenuAction::OnTop(!top))),
            Rule,
            Item(
                "picture-in-picture-2",
                "작은 창",
                send(MenuAction::Mini(!mini)),
            ),
            Item("eye-off", "창 숨기기", send(MenuAction::Toggle)),
            Item("log-out", "종료", send(MenuAction::Quit)),
        ]
    }

    /// 창 전체를 덮어, 메뉴 밖을 누르면 닫히게 한다.
    pub(super) fn draw_menu(
        &self,
        colors: &Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let menu = self.menu.as_ref()?;
        let entries = self.entries(menu, cx);
        let room = window.viewport_size();
        let x = menu.at.x.min(room.width - px(WIDTH + EDGE)).max(px(EDGE));
        let y = menu.at.y.min(room.height - height(&entries)).max(px(0.));
        let mut list = div()
            .id("menu")
            .occlude()
            .absolute()
            .left(x)
            .top(y)
            .w(px(WIDTH))
            .p(px(EDGE - 1.))
            .border_1()
            .border_color(rgb(colors.edge))
            .rounded(px(10.))
            .bg(rgb(colors.inset))
            .shadow_lg();
        for (i, entry) in entries.into_iter().enumerate() {
            let (picture, name, on, click) = match entry {
                Entry::Rule => {
                    let rule = div().h(px(1.)).my(px(4.)).bg(rgb(colors.line));
                    list = list.child(rule);
                    continue;
                }
                Entry::Noise(now) => {
                    list = list.child(self.draw_noise(now, menu, colors, cx));
                    continue;
                }
                Entry::Item(picture, name, click) => (picture, name, false, click),
                Entry::Check(picture, name, on, click) => (picture, name, on, click),
            };
            let raised = colors.raised;
            list = list.child(
                div()
                    .id(("menu item", i))
                    .h(px(ITEM))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(move |item| item.bg(rgb(raised)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.menu = None;
                        click(this, window, cx);
                        cx.notify();
                    }))
                    .child(icon(picture, 16., colors.accent))
                    .child(div().flex_1().child(name))
                    .children(on.then(|| icon("check", 16., colors.accent))),
            );
        }
        let close =
            |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.menu = None;
                cx.notify();
            };
        let cover = div()
            .id("menu cover")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_mouse_down(MouseButton::Left, cx.listener(close))
            .on_mouse_down(MouseButton::Right, cx.listener(close));
        let shape = Animation::new(Duration::from_millis(120));
        Some(cover.child(list.with_animation("menu in", shape, |list, at| list.opacity(at))))
    }

    fn draw_noise(&self, now: u8, menu: &Menu, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let mut row = div()
            .h(px(ITEM))
            .flex()
            .items_center()
            .gap(px(2.))
            .pl(px(10.))
            .pr(px(4.))
            .child(icon("audio-lines", 16., colors.accent))
            .child(div().flex_1().pl(px(8.)).child("소음 제어"));
        for (name, mode) in [("끔", 0), ("노이즈 캔슬링", 1), ("주변 소리", 2)] {
            let look = if mode == now {
                Look::Primary
            } else {
                Look::Ghost
            };
            let id = menu.usb_id.clone().unwrap_or_default();
            let picture = icons::of_choice(name).unwrap_or("info");
            let choose = icon_button(name, picture, name, look, colors).h(px(28.));
            row = row.child(choose.on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                let line = LINES.iter().find(|l| l.id == settings::NOISE);
                if let Some(line) = line {
                    this.edit(&id, line, 0, mode, cx);
                }
                cx.notify();
            })));
        }
        row
    }
}

fn height(entries: &[Entry]) -> Pixels {
    let lines = entries.iter().map(|entry| match entry {
        Entry::Rule => RULE,
        _ => ITEM,
    });
    px(lines.sum::<f32>() + EDGE * 2.)
}
