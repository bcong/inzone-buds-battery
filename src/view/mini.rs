//! 배터리 숫자만 남긴 얇은 창

use super::icons::icon;
use super::parts::{Look, Palette, icon_button, spinner, tip};
use super::{IN_LINE, View};
use crate::app::{Battery, Cell, MenuAction, Message, Row};
use gpui_kit::*;

const LINE: f32 = 42.;
const WIDTH: f32 = 206.;
const BUTTONS: f32 = 78.;
const EDGE: f32 = 12.;

pub(super) fn size_of(battery: &Battery) -> Size<Pixels> {
    let cards = battery.cards().max(1);
    let across = cards.min(IN_LINE) as f32;
    let down = cards.div_ceil(IN_LINE) as f32;
    size(
        px(across * WIDTH + BUTTONS + EDGE + 2.),
        px(down * LINE + 2.),
    )
}

impl View {
    pub(super) fn draw_mini(
        &self,
        rows: &[Row],
        base: &Palette,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let battery = self.battery.read(cx);
        let messages = battery.messages().clone();
        let nothing = rows.is_empty().then(|| {
            let line = div()
                .h(px(LINE))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(rgb(colors.muted));
            if battery.scanned {
                line.child(icon("usb", 16., colors.muted))
                    .child("동글 없음")
            } else {
                line.child(spinner(16., colors.muted, cx))
                    .child("버즈를 찾는 중")
            }
        });
        let sets = rows.iter().map(|row| {
            let color = row.color;
            draw_set(row, &base.tinted(Some(color)))
        });
        let larger = icon_button("larger", "maximize-2", "큰 창으로", Look::Ghost, colors)
            .w(px(34.))
            .on_click({
                let messages = messages.clone();
                move |_, _, _| {
                    let _ = messages.try_send(Message::Menu(MenuAction::Mini(false)));
                }
            });
        let hide = icon_button("hide", "minus", "창 숨기기", Look::Ghost, colors)
            .w(px(34.))
            .on_click(move |_, _, _| {
                let _ = messages.try_send(Message::Toggle);
            });
        div()
            .id("mini")
            .size_full()
            .flex()
            .items_start()
            .pl(px(EDGE))
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Right, self.right_click(None, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .children(nothing)
                    .children(sets),
            )
            .child(
                div()
                    .flex_none()
                    .h(px(LINE))
                    .pr(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(larger)
                    .child(hide),
            )
    }
}

fn draw_set(row: &Row, colors: &Palette) -> Stateful<Div> {
    // 창이 얇아 한 줄만 들어간다
    let text = format!("{}: {}", row.name, row.status);
    let color = if row.linked {
        colors.accent
    } else {
        colors.muted
    };
    let buds = row.buds.iter().zip(["L", "R"]);
    div()
        .id(SharedString::from(row.usb_id.clone()))
        .w(px(WIDTH))
        .h(px(LINE))
        .flex()
        .items_center()
        .gap(px(12.))
        .whitespace_nowrap()
        .tooltip(tip(text, colors))
        .child(icon("headphones", 18., color))
        .children(buds.map(|(cell, letter)| draw_part(cell, letter, colors)))
        .child(draw_part(
            &row.case,
            icon("case", 16., colors.muted),
            colors,
        ))
}

fn draw_part(cell: &Cell, mark: impl IntoElement, colors: &Palette) -> Div {
    let color = match cell.percent {
        _ if !cell.live => colors.muted,
        _ if cell.charging => colors.charging,
        Some(0..=15) => colors.empty,
        Some(16..=30) => colors.low,
        _ => colors.text,
    };
    let percent = match cell.percent {
        Some(percent) if cell.estimated => format!("약 {percent}"),
        Some(percent) => percent.to_string(),
        None => "–".into(),
    };
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .text_size(px(13.))
        .text_color(rgb(colors.muted))
        .child(mark)
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .child(percent),
        )
}
