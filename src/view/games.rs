//! 옵션의 게임 쪽: 게임마다 켜져 있는 동안 쓸 소음 제어와 음량

use super::View;
use super::icons::icon;
use super::panel::{choice, chosen, group, list};
use super::parts::{self, Click, Look, Palette, button, icon_button, labeled, tile};
use crate::games::{self, Game};
use gpui_kit::*;

/// 고를 프로그램을 찾는 중이거나 찾은 것
pub(super) enum Picking {
    Looking(#[expect(dead_code, reason = "버리면 찾기를 그만둔다")] Task<()>),
    /// 파일 이름과 창 제목
    Found(Vec<(String, String)>),
}

const LOUDEST: u8 = 30;
const STEP: i8 = 2;

impl View {
    pub(super) fn draw_games(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let (text, name, picture, look) = if self.picking.is_some() {
            (
                "지금 켜져 있는 프로그램에서 고르세요",
                "취소",
                "x",
                Look::Outline,
            )
        } else {
            (
                "켜져 있는 동안만 바꾸고, 끝나면 원래대로 돌립니다",
                "게임 추가",
                "plus",
                Look::Primary,
            )
        };
        let color = match look {
            Look::Primary => colors.on_accent,
            Look::Outline | Look::Ghost => colors.text,
        };
        let head = div()
            .flex_none()
            .px(px(8.))
            .h(px(44.))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .text_size(px(13.))
                    .text_color(rgb(colors.muted))
                    .child(text),
            )
            .child(
                button("pick", labeled(picture, name, color), look, colors)
                    .on_click(cx.listener(|this, _, _, cx| this.pick_game(cx))),
            );
        let games = &self.battery.read(cx).saved.games;
        let note = |picture, text: &'static str| {
            div()
                .p(px(8.))
                .text_color(rgb(colors.muted))
                .child(labeled(picture, text, colors.muted))
                .into_any_element()
        };
        let body = match &self.picking {
            Some(Picking::Looking(_)) => div()
                .p(px(8.))
                .text_color(rgb(colors.muted))
                .child(parts::busy("프로그램을 찾는 중", 16., colors.muted, cx))
                .into_any_element(),
            Some(Picking::Found(found)) => {
                let found: Vec<(String, String)> = found
                    .iter()
                    .filter(|(exe, _)| !games.contains_key(exe))
                    .cloned()
                    .collect();
                if found.is_empty() {
                    note(
                        "info",
                        "더할 프로그램이 없습니다. 게임을 켠 뒤 다시 누르세요.",
                    )
                } else {
                    let lines: Vec<Div> = found
                        .into_iter()
                        .map(|(exe, title)| draw_program(exe, title, colors, cx))
                        .collect();
                    list("programs", lines, colors).into_any_element()
                }
            }
            None if games.is_empty() => note(
                "gamepad-2",
                "게임을 켜 둔 채로 ‘게임 추가’를 누르면 고를 수 있습니다.",
            ),
            None => {
                let games: Vec<(String, Game)> =
                    games.iter().map(|(e, g)| (e.clone(), g.clone())).collect();
                let lines: Vec<Div> = games
                    .into_iter()
                    .map(|(exe, game)| self.draw_game(&exe, &game, colors, cx))
                    .collect();
                list("games", lines, colors).into_any_element()
            }
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(head)
            .child(div().flex_1().min_h_0().child(body))
    }

    /// 고르기를 시작하거나 그만둔다.
    fn pick_game(&mut self, cx: &mut Context<Self>) {
        self.picking = self.picking.is_none().then(|| {
            Picking::Looking(cx.spawn(async move |this, cx| {
                let found = cx.background_spawn(async { games::open_programs() }).await;
                let _ = this.update(cx, |this, cx| {
                    this.picking = Some(Picking::Found(found));
                    cx.notify();
                });
            }))
        });
        cx.notify();
    }

    fn draw_game(&self, exe: &str, game: &Game, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let key = |what: &str| SharedString::from(format!("{what} {exe}"));
        // 누르면 게임의 설정이 이렇게 바뀐다
        let set = |game: Option<Game>, cx: &mut Context<Self>| -> Click {
            let exe = exe.to_owned();
            Box::new(cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                this.battery
                    .update(cx, |battery, cx| battery.set_game(&exe, game.clone(), cx));
            }))
        };
        let battery = self.battery.read(cx);
        let playing = battery.is_playing(exe);
        let start = game.volume.or(battery.volume()).unwrap_or(LOUDEST / 2);
        let state = if playing {
            labeled("play", format!("{exe}, 켜져 있음"), colors.accent)
        } else {
            div().truncate().child(exe.to_owned())
        };
        let head = title(&game.name, state, colors).child(
            icon_button(key("delete"), "x", "목록에서 빼기", Look::Ghost, colors)
                .on_click(set(None, cx)),
        );
        let mut noise = group(colors);
        let modes = [
            ("그대로", None),
            ("끔", Some(0)),
            ("노이즈 캔슬링", Some(1)),
            ("주변 소리", Some(2)),
        ];
        for (name, mode) in modes {
            let new = Game {
                noise: mode,
                ..game.clone()
            };
            let id = ElementId::from(key(name));
            noise = noise
                .child(choice(id, name, game.noise == mode, colors).on_click(set(Some(new), cx)));
        }
        let with = |volume: Option<u8>| {
            Some(Game {
                volume,
                ..game.clone()
            })
        };
        let step = |by: i8| {
            // 처음 누르면 지금 음량에서 시작한다
            let to = match game.volume {
                Some(now) => now.saturating_add_signed(by).min(LOUDEST),
                None => start,
            };
            with(Some(to))
        };
        let small = |id: &str, picture, name: &'static str| {
            icon_button(key(id), picture, name, Look::Ghost, colors)
                .w(px(32.))
                .h(px(28.))
        };
        let mut volume = group(colors)
            .items_center()
            .child(
                button(key("same"), "그대로", chosen(game.volume.is_none()), colors)
                    .h(px(28.))
                    .on_click(set(with(None), cx)),
            )
            .child(small("quieter", "minus", "작게").on_click(set(step(-STEP), cx)));
        if let Some(level) = game.volume {
            volume = volume.child(
                div()
                    .w(px(28.))
                    .text_center()
                    .font_weight(FontWeight::MEDIUM)
                    .child(level.to_string()),
            );
        }
        let volume = volume.child(small("louder", "plus", "크게").on_click(set(step(STEP), cx)));
        let label = |text: &'static str| {
            div()
                .text_size(px(13.))
                .text_color(rgb(colors.muted))
                .child(text)
        };
        let choices = div()
            .pl(px(42.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(label("소음 제어"))
            .child(noise)
            .child(div().flex_1())
            .child(label("버즈 음량"))
            .child(volume);
        div()
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(head)
            .child(choices)
    }
}

fn draw_program(exe: String, name: String, colors: &Palette, cx: &mut Context<View>) -> Div {
    let key = SharedString::from(format!("add {exe}"));
    let line = title(&name, div().truncate().child(exe.clone()), colors);
    let add = cx.listener(move |this, _: &ClickEvent, _, cx| {
        this.picking = None;
        let game = Game {
            name: name.chars().take(40).collect(),
            ..Game::default()
        };
        this.battery
            .update(cx, |battery, cx| battery.set_game(&exe, Some(game), cx));
    });
    line.py(px(8.))
        .child(button(key, "추가", Look::Outline, colors).on_click(add))
}

/// 창 제목과 그 아래의 작은 글자
fn title(name: &str, below: Div, colors: &Palette) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(tile(icon("gamepad-2", 18., colors.accent), colors))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .line_height(px(19.))
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(name.to_owned()),
                )
                .child(below.text_size(px(13.)).text_color(rgb(colors.muted))),
        )
}
