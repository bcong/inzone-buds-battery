//! 배터리 창

use crate::app::{Battery, Cell, Message, Row};
use gpui_kit::base::input::{Input, InputEvent, InputState};
use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
};

const WIDTH: f32 = 330.;
const ROW: f32 = 112.;
const PADDING: f32 = 14.;
const GAP: f32 = 25.;

pub struct View {
    battery: Entity<Battery>,
    rows: usize,
    renaming: Option<Renaming>,
    _subscriptions: Vec<Subscription>,
}

/// 이름을 고치는 중인 줄
struct Renaming {
    usb_id: String,
    input: Entity<InputState>,
    _subscription: Subscription,
}

pub fn open(
    battery: Entity<Battery>,
    state: &Battery,
    cx: &mut Context<Battery>,
) -> Task<Result<WindowHandle<View>>> {
    let rows = state.rows.len();
    let on_top = state.saved.on_top;
    let size = window_size(rows, max_height(cx));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(place(
            state.saved.position,
            size,
            cx,
        ))),
        titlebar: None,
        kind: WindowKind::PopUp,
        focus: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        round_corners(window);
        set_on_top(window, on_top);
        cx.new(|cx| View::new(battery, rows, window, cx))
    })
}

/// 저장한 자리가 지금 있는 모니터 안이면 그 자리, 아니면 주 모니터 오른쪽 아래
fn place(saved: Option<(f32, f32)>, size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    if let Some((x, y)) = saved {
        let bounds = Bounds::new(point(px(x), px(y)), size);
        if cx
            .displays()
            .iter()
            .any(|d| d.bounds().contains(&bounds.center()))
        {
            return bounds;
        }
    }
    let area = cx
        .primary_display()
        .map_or(Bounds::default(), |d| d.visible_bounds());
    let corner = area.bottom_right();
    Bounds::new(
        point(
            corner.x - size.width - px(16.),
            corner.y - size.height - px(16.),
        ),
        size,
    )
}

/// 동글이 아주 많으면 화면 높이에서 멈추고 나머지는 스크롤로 본다.
fn max_height(cx: &App) -> Pixels {
    cx.primary_display()
        .map_or(px(600.), |d| d.visible_bounds().size.height - px(32.))
}

fn window_size(rows: usize, max_height: Pixels) -> Size<Pixels> {
    let rows = rows as f32;
    let height = if rows == 0. {
        72.
    } else {
        rows * ROW + (rows - 1.) * GAP + PADDING * 2.
    };
    size(px(WIDTH), px(height).min(max_height))
}

fn hwnd(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut c_void)),
        _ => None,
    }
}

fn round_corners(window: &Window) {
    let Some(hwnd) = hwnd(window) else { return };
    let round = DWMWCP_ROUND;
    // SAFETY: 살아 있는 창의 핸들이고 값의 주소와 크기가 맞는다. Windows 10에서는 오류만 돌아온다.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const round).cast(),
            size_of_val(&round) as u32,
        )
    };
}

pub fn set_on_top(window: &Window, on: bool) {
    let Some(hwnd) = hwnd(window) else { return };
    let order = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: 살아 있는 창의 앞뒤 순서만 바꾼다.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            Some(order),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

struct Palette {
    back: u32,
    line: u32,
    track: u32,
    text: u32,
    muted: u32,
    old: u32,
    good: u32,
    low: u32,
    empty: u32,
    charging: u32,
}

const LIGHT: Palette = Palette {
    back: 0xFFFFFF,
    line: 0xE3E6EA,
    track: 0xE3E6EA,
    text: 0x1B1D21,
    muted: 0x5B626D,
    old: 0xA3A9B2,
    good: 0x1E9E5A,
    low: 0xC77700,
    empty: 0xD03030,
    charging: 0x1F6FD6,
};

const DARK: Palette = Palette {
    back: 0x1D1F23,
    line: 0x34373E,
    track: 0x3A3E46,
    text: 0xF1F2F4,
    muted: 0xA9AFB9,
    old: 0x6B717B,
    good: 0x4CC985,
    low: 0xF5B041,
    empty: 0xFF6B63,
    charging: 0x5AA9FF,
};

impl View {
    fn new(
        battery: Entity<Battery>,
        rows: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe_in(&battery, window, |this, battery, window, cx| {
                let rows = battery.read(cx).rows.len();
                if rows != this.rows {
                    this.rows = rows;
                    window.resize(window_size(rows, max_height(cx)));
                }
                cx.notify();
            }),
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe_window_bounds(window, |this, window, cx| {
                let origin = window.bounds().origin;
                this.battery.update(cx, |battery, _| battery.moved(origin));
            }),
        ];
        Self {
            battery,
            rows,
            renaming: None,
            _subscriptions: subscriptions,
        }
    }

    fn start_renaming(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(row.name.clone()));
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

    fn finish_renaming(&mut self, cx: &mut Context<Self>) {
        if let Some(Renaming { usb_id, input, .. }) = self.renaming.take() {
            let name = input.read(cx).value();
            self.battery
                .update(cx, |battery, cx| battery.rename(&usb_id, &name, cx));
            cx.notify();
        }
    }

    fn draw_name(&self, row: &Row, colors: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = SharedString::from(format!("name {}", row.usb_id));
        // occlude: 이 자리는 창 끌기 대신 클릭을 받는다
        let name = div().id(id).occlude().flex_none().text_size(px(14.));
        if let Some(renaming) = self.renaming.as_ref().filter(|r| r.usb_id == row.usb_id) {
            return name
                .w(px(120.))
                .px(px(4.))
                .border_1()
                .border_color(rgb(colors.charging))
                .rounded(px(4.))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        this.renaming = None;
                        cx.notify();
                    }
                }))
                .child(Input::new(&renaming.input));
        }
        let target = row.clone();
        name.max_w(px(120.))
            .truncate()
            .cursor_pointer()
            .font_weight(FontWeight::BOLD)
            .hover(|name| name.underline())
            .on_click(
                cx.listener(move |this, _, window, cx| this.start_renaming(&target, window, cx)),
            )
            .child(row.name.clone())
    }

    fn draw_row(&self, row: &Row, colors: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut head = div().h(px(22.)).flex().items_center().gap(px(6.));
        if let Some((_, swatch)) = row.color {
            let dot = div().size(px(11.)).flex_none().rounded_full().border_1();
            head = head.child(dot.border_color(rgb(colors.old)).bg(rgb(swatch)));
        }
        head = head.child(self.draw_name(row, colors, cx));
        if let Some((color, _)) = row.color {
            head = head.child(div().flex_none().child(color));
        }
        let case = match (row.case.percent, row.case.charging) {
            (Some(percent), true) => format!("케이스 {percent}% 충전 중"),
            (Some(percent), false) => format!("케이스 {percent}%"),
            (None, _) => "케이스 –".into(),
        };
        let case_color = if row.case.live {
            colors.text
        } else {
            colors.muted
        };
        let status = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_color(rgb(colors.muted));
        div()
            .id(SharedString::from(row.usb_id.clone()))
            .h(px(ROW))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                head.child(status.child(row.status.clone()))
                    .child(div().flex_none().text_color(rgb(case_color)).child(case)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(18.))
                    .children(row.buds.iter().map(|c| draw_bud(c, colors))),
            )
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = match window.appearance() {
            WindowAppearance::Light | WindowAppearance::VibrantLight => &LIGHT,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => &DARK,
        };
        let battery = self.battery.read(cx);
        let messages = battery.messages().clone();
        let rows = battery.rows.clone();
        let mut page = div()
            .id("battery")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .px(px(18.))
            .py(px(PADDING))
            .bg(rgb(colors.back))
            .text_color(rgb(colors.text))
            .text_size(px(12.))
            .font_family("Malgun Gothic")
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Right, move |_, _, _| {
                let _ = messages.try_send(Message::WindowMenu);
            });
        if rows.is_empty() {
            page = page.child("INZONE Buds USB 동글을 꽂으면 여기에 배터리가 표시됩니다.");
        }
        for (i, row) in rows.iter().enumerate() {
            if i > 0 {
                let line = div().h(px(1.)).flex_none().my(px((GAP - 1.) / 2.));
                page = page.child(line.bg(rgb(colors.line)));
            }
            page = page.child(self.draw_row(row, colors, cx));
        }
        page
    }
}

fn draw_bud(cell: &Cell, colors: &Palette) -> Div {
    let percent = cell.percent.map_or("–".into(), |p| format!("{p}%"));
    let number = if cell.live { colors.text } else { colors.muted };
    let bar = match cell.percent.unwrap_or(0) {
        _ if !cell.live => colors.old,
        _ if cell.charging => colors.charging,
        0..=15 => colors.empty,
        16..=30 => colors.low,
        _ => colors.good,
    };
    let filled = relative(f32::from(cell.percent.unwrap_or(0)) / 100.);
    let muted = || div().text_color(rgb(colors.muted)).whitespace_nowrap();
    let number = div()
        .text_size(px(24.))
        .text_color(rgb(number))
        .child(percent);
    let track = div()
        .mt(px(3.))
        .h(px(5.))
        .rounded_full()
        .bg(rgb(colors.track));
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(muted().line_height(px(16.)).child(cell.part))
        .child(number.line_height(px(32.)).font_weight(FontWeight::BOLD))
        .child(track.child(div().h_full().w(filled).rounded_full().bg(rgb(bar))))
        .child(
            muted()
                .mt(px(5.))
                .line_height(px(16.))
                .text_size(px(11.))
                .child(cell.note.clone()),
        )
}
