//! 설정 동기화 화면: 바뀔 항목을 모두 보여 주고, 확인하면 바꾼다.

use super::icons::{self, icon};
use super::parts::{self, Look, Palette, button, labeled};
use super::{PAD, Page, TITLE, View};
use crate::app::{Plan, PlanCell, PlanLine};
use gpui_kit::*;

/// 이름 칸, 값 칸, 줄 높이
const LABEL: f32 = 156.;
const VALUE: f32 = 208.;
const LINE: f32 = 34.;
const TEXT_LINE: f32 = 19.;
/// 표를 뺀 높이: 기준 고르기, 표 머리, 안내, 단추
const HEAD: f32 = 54.;
const NOTE: f32 = 62.;
const FOOT: f32 = 44.;
const UNREAD: &str = "읽기 전";

pub fn height(plan: &Plan) -> f32 {
    let table: f32 = plan.lines.iter().map(line_height).sum();
    TITLE + PAD + 2. + 40. + HEAD + table + 10. + NOTE + FOOT + PAD
}

pub fn width(plan: &Plan) -> f32 {
    PAD * 2. + 10. + LABEL + VALUE * plan.columns.len() as f32
}

fn text_lines(text: &str) -> f32 {
    text.lines().count().max(1) as f32
}

fn line_height(line: &PlanLine) -> f32 {
    let source = line.source.as_deref().unwrap_or(UNREAD);
    let targets = line.targets.iter().map(|cell| cell_text(cell, source));
    let most = targets
        .map(|text| text_lines(&text))
        .fold(text_lines(source), f32::max);
    LINE + (most - 1.) * TEXT_LINE
}

/// "지금 → 바뀔 값". 칸보다 길면 줄을 나눈다.
fn cell_text(cell: &PlanCell, source: &str) -> String {
    let now = cell.now.as_deref().unwrap_or(UNREAD);
    if !cell.changes {
        return now.to_owned();
    }
    let long = now.chars().count() + source.chars().count() > 14;
    let gap = if long || source.contains('\n') {
        "\n→ "
    } else {
        " → "
    };
    format!("{now}{gap}{source}")
}

impl View {
    pub(super) fn draw_sync(
        &self,
        source: &str,
        plan: &Plan,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let rows = &self.battery.read(cx).rows;
        let waiting = rows.iter().any(|r| r.pending > 0);
        let choices: Vec<(String, String)> = rows
            .iter()
            .map(|r| (r.usb_id.clone(), r.name.clone()))
            .collect();
        let muted = || div().text_color(rgb(colors.muted));
        let cell = || div().w(px(VALUE)).flex_none().px(px(8.));

        let mut choose = div().h(px(40.)).flex().gap(px(6.));
        let title = muted().h(px(32.)).flex().items_center().pr(px(4.));
        choose = choose.child(title.child("기준으로 삼을 버즈"));
        for (id, name) in choices {
            let look = if id == source {
                Look::Primary
            } else {
                Look::Outline
            };
            let key = SharedString::from(format!("source {id}"));
            choose = choose.child(button(key, name, look, colors).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.go(Page::Sync(id.clone()), window, cx);
                },
            )));
        }

        // 기준 다음 칸부터가 바꿀 버즈다
        let chosen: Vec<bool> = plan.columns[1..]
            .iter()
            .map(|column| !self.skipped.contains(&column.usb_id))
            .collect();
        let all = chosen.iter().all(|on| *on);
        let changes = plan
            .lines
            .iter()
            .flat_map(|line| line.targets.iter().zip(&chosen))
            .filter(|(cell, on)| cell.changes && **on)
            .count();

        let mut heads = div().h(px(HEAD)).flex_none().flex().items_center();
        let mut corner = div().w(px(LABEL)).flex_none().line_height(px(TEXT_LINE));
        if chosen.len() > 1 {
            let others: Vec<String> = plan.columns[1..]
                .iter()
                .map(|column| column.usb_id.clone())
                .collect();
            let click = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.skipped.clear();
                if all {
                    this.skipped.extend(others.iter().cloned());
                }
                cx.notify();
            });
            corner = corner.child(
                div()
                    .id("sync all")
                    .occlude()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(|all| all.opacity(0.8))
                    .on_click(click)
                    .child(parts::checkbox(all, colors))
                    .child("모두 바꾸기"),
            );
        }
        heads = heads.child(corner);
        for (i, column) in plan.columns.iter().enumerate() {
            let on = i == 0 || chosen[i - 1];
            let state = match (i, on, column.linked) {
                (0, ..) => "기준 값",
                (_, false, _) => "그대로 둠",
                (_, true, true) => "바로 바뀜",
                (_, true, false) => "다음에 연결되면 바뀜",
            };
            let name = div().truncate().font_weight(FontWeight::SEMIBOLD);
            let text = div()
                .min_w_0()
                .child(name.child(column.name.clone()))
                .child(muted().text_size(px(13.)).child(state));
            let head = cell()
                .id(SharedString::from(format!("target {}", column.usb_id)))
                .flex()
                .items_center()
                .gap(px(8.))
                .line_height(px(TEXT_LINE));
            if i == 0 {
                heads = heads.child(head.child(text));
                continue;
            }
            let id = column.usb_id.clone();
            heads = heads.child(
                head.occlude()
                    .cursor_pointer()
                    .hover(|head| head.opacity(0.8))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.skipped.remove(&id) {
                            this.skipped.insert(id.clone());
                        }
                        cx.notify();
                    }))
                    .child(parts::checkbox(on, colors))
                    .child(text),
            );
        }

        let mut table = div()
            .id("sync table")
            .occlude()
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .border_t_1()
            .border_b_1()
            .border_color(rgb(colors.line))
            .py(px(4.))
            .line_height(px(TEXT_LINE));
        for (at, line) in plan.lines.iter().enumerate() {
            let source = line.source.as_deref().unwrap_or(UNREAD);
            let mut drawn = div().h(px(line_height(line))).flex().py(px(2.));
            if self.opening.is_some() {
                let bone = |part: &'static str, width| {
                    let bone = parts::bone((part, at), px(width), 14., colors);
                    div().flex().flex_none().items_center().child(bone)
                };
                drawn = drawn.child(bone("label", 110.).w(px(LABEL)));
                drawn = drawn.child(bone("source", 90.).w(px(VALUE)).px(px(8.)));
                drawn = drawn.child(bone("target", 130.).w(px(VALUE)).px(px(8.)));
                table = table.child(drawn);
                continue;
            }
            if at > 0 {
                drawn = drawn.border_t_1().border_color(rgb(colors.line));
            }
            drawn = drawn
                .child(
                    div()
                        .w(px(LABEL))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(icon(icons::of(line.label), 16., colors.accent))
                        .child(line.label),
                )
                .child(
                    cell()
                        .flex()
                        .items_center()
                        .text_color(rgb(colors.muted))
                        .child(source.to_owned()),
                );
            for (target, on) in line.targets.iter().zip(&chosen) {
                let shown = if *on {
                    cell_text(target, source)
                } else {
                    target.now.clone().unwrap_or_else(|| UNREAD.into())
                };
                let text = cell().flex().items_center().rounded(px(6.)).child(shown);
                drawn = drawn.child(if target.changes && *on {
                    text.font_weight(FontWeight::SEMIBOLD)
                        .bg(rgba((colors.accent << 8) | 0x38))
                } else {
                    text.text_color(rgb(colors.muted))
                        .opacity(if *on { 1. } else { 0.5 })
                });
            }
            table = table.child(drawn);
        }

        let apply = if changes == 0 {
            let label = if chosen.contains(&true) {
                "바꿀 것이 없음"
            } else {
                "바꿀 버즈를 고르세요"
            };
            button("sync apply", label, Look::Ghost, colors).cursor_default()
        } else {
            let source = source.to_owned();
            let label = format!("{changes}곳 바꾸기");
            let label = labeled("check", label, colors.on_accent);
            button("sync apply", label, Look::Primary, colors).on_click(cx.listener(
                move |this, _, window, cx| {
                    let skipped = this.skipped.clone();
                    this.battery
                        .update(cx, |battery, cx| battery.sync(&source, &skipped, cx));
                    this.go(Page::Home, window, cx);
                },
            ))
        };
        let close = button(
            "sync close",
            labeled("x", "취소", colors.muted),
            Look::Outline,
            colors,
        )
        .on_click(cx.listener(|this, _, window, cx| this.go(Page::Home, window, cx)));
        let stop = waiting.then(|| {
            let label = "기다리는 변경 지우기";
            button("sync stop", label, Look::Outline, colors).on_click(cx.listener(
                |this, _, _, cx| {
                    this.battery
                        .update(cx, |battery, cx| battery.cancel_sync(cx));
                    cx.notify();
                },
            ))
        });
        let note = "음소거 상태는 그대로 둡니다. 이퀄라이저와 공간 음향은 버즈가 아니라 PC의 INZONE Hub에 저장돼 여기서 바꾸지 않습니다.";
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px(px(4.))
            .child(choose)
            .child(heads)
            .child(table)
            .child(
                muted()
                    .h(px(NOTE))
                    .flex_none()
                    .pt(px(8.))
                    .text_size(px(13.))
                    .line_height(px(TEXT_LINE))
                    .child(note),
            )
            .child(
                div()
                    .h(px(FOOT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .children(stop)
                    .child(div().flex_1())
                    .child(close)
                    .child(apply),
            )
    }
}
