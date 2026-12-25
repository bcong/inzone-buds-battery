//! 배터리 창: 버즈 카드를 좌우로 놓고, 누른 버즈의 설정과 정보를 아래에 연다.

mod games;
mod icons;
mod menu;
mod mini;
mod panel;
mod parts;
mod sync;

use crate::app::{Battery, Cell, Color, MenuAction, Message, Row};
use crate::news;
use crate::update::{self, Update};
use gpui_kit::*;
pub use icons::Icons;
use panel::{Level, Options, Renaming};
pub use parts::app_icon;
use parts::{Look, Palette, icon_button, tile, tip};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowPos,
    SystemParametersInfoW,
};
use windows_core::BOOL;

const PAD: f32 = 16.;
const GAP: f32 = 12.;
const TITLE: f32 = 52.;
const CARD_WIDTH: f32 = 292.;
const CARD_HEIGHT: f32 = 284.;
/// 탭을 바꿔도 창이 들썩이지 않게 모든 탭이 같은 높이를 쓴다
const PANEL_HEIGHT: f32 = 352.;
/// 버즈를 막 열었을 때 자리만 보여 주는 시간
const OPENING: Duration = Duration::from_millis(160);
/// 한 줄에 놓는 카드 수. 넘으면 다음 줄로 간다.
const IN_LINE: usize = 4;

pub struct View {
    battery: Entity<Battery>,
    size: Size<Pixels>,
    page: Page,
    /// 마지막으로 본 탭. 다른 버즈를 열어도 그대로 둔다.
    tab: Tab,
    /// 터치 탭에서 보고 있는 쪽
    side: u8,
    options: Options,
    /// 게임을 더하려고 고르는 중인 프로그램들
    picking: Option<games::Picking>,
    /// 동기화에서 뺀 버즈. 화면을 새로 열면 비워 모두 고른 상태로 시작한다.
    skipped: BTreeSet<String>,
    /// 마우스를 올린 카드
    hovered: Option<String>,
    /// 있는 동안 새로 연 화면에 자리만 보여 준다
    opening: Option<Task<()>>,
    /// 사람이 놓은 창 자리. 펼치느라 밀려났거나 화면이 좁아졌어도 접거나 다시 켜면 여기로 돌아간다.
    home: Point<Pixels>,
    /// 마지막으로 프로그램이 옮겨 놓은 자리. 다르면 사람이 끌어 옮긴 것이다.
    placed: Point<Pixels>,
    levels: Vec<Level>,
    /// 기능을 고르는 중인 터치 동작(쪽, 두드리는 방법)
    choosing: Option<(u8, u8)>,
    renaming: Option<Renaming>,
    menu: Option<menu::Menu>,
    /// 색 번호와 선 색별 버즈 그림
    pictures: BTreeMap<(u8, u32), Arc<Image>>,
    font: SharedString,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

type OnMouseDown = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

#[derive(Clone, PartialEq)]
enum Page {
    Home,
    Device(String, Tab),
    /// 기준으로 고른 버즈
    Sync(String),
    Options,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Sound,
    Noise,
    Touch,
    Power,
    Buds,
    History,
    Facts,
}

pub fn open(
    battery: Entity<Battery>,
    state: &Battery,
    cx: &mut Context<Battery>,
) -> Task<Result<WindowHandle<View>>> {
    cx.set_reduce_motion(!animates());
    let on_top = state.saved.on_top;
    let size = page_size(&Page::Home, state, max_size(cx));
    let (display, bounds) = place(state.saved.position, size, cx);
    let options = WindowOptions {
        // 정해 주지 않으면 주 모니터로 보고, 다른 모니터의 자리는 무시된다
        display_id: display,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        kind: WindowKind::PopUp,
        focus: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        frame(window);
        set_on_top(window, on_top);
        // 창을 만들 때 테두리만큼 어긋난 자리를 저장한 자리로 맞춘다
        let placed = fit(window, bounds, true, cx);
        cx.new(|cx| View::new(battery, bounds, placed, window, cx))
    })
}

/// Windows 접근성 설정의 "애니메이션 효과"가 켜져 있는지
fn animates() -> bool {
    let mut on = BOOL(1);
    // SAFETY: 켜짐 여부를 `on` 하나에 받아 쓰기만 한다.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_err() || on.as_bool()
}

/// 저장한 자리와 그 자리의 모니터. 저장한 적이 없으면 주 모니터 오른쪽 아래
fn place(
    saved: Option<(f32, f32)>,
    size: Size<Pixels>,
    cx: &App,
) -> (Option<DisplayId>, Bounds<Pixels>) {
    if let Some((x, y)) = saved {
        let bounds = Bounds::new(point(px(x), px(y)), size);
        return (nearest(bounds, cx).map(|d| d.id()), bounds);
    }
    let display = cx.primary_display();
    let area = display
        .as_ref()
        .map_or(Bounds::default(), |d| d.visible_bounds());
    let corner = area.bottom_right() - point(size.width + px(16.), size.height + px(16.));
    (display.map(|d| d.id()), Bounds::new(corner, size))
}

/// 창 가운데가 있는 모니터. 모든 모니터를 벗어났으면 가장 가까운 것
fn nearest(window: Bounds<Pixels>, cx: &App) -> Option<std::rc::Rc<dyn PlatformDisplay>> {
    let center = window.center();
    let away = |display: &std::rc::Rc<dyn PlatformDisplay>| {
        let inside = hold(Bounds::new(center, Size::default()), display.bounds());
        let off = center - inside;
        f32::from(off.x).hypot(f32::from(off.y))
    };
    let displays = cx.displays().into_iter();
    displays.min_by(|a, b| away(a).total_cmp(&away(b)))
}

/// 화면 밖으로 나간 만큼만 안으로 당겨 화면 끝에 맞춘 자리
fn hold(window: Bounds<Pixels>, screen: Bounds<Pixels>) -> Point<Pixels> {
    let low = screen.bottom_right();
    point(
        window
            .left()
            .min(low.x - window.size.width)
            .max(screen.left()),
        window
            .top()
            .min(low.y - window.size.height)
            .max(screen.top()),
    )
}

/// 동글이 아주 많으면 화면 크기에서 멈추고 나머지는 스크롤로 본다.
fn max_size(cx: &App) -> Size<Pixels> {
    cx.primary_display().map_or(size(px(800.), px(600.)), |d| {
        d.visible_bounds().size - size(px(32.), px(32.))
    })
}

fn page_size(page: &Page, battery: &Battery, most: Size<Pixels>) -> Size<Pixels> {
    if battery.mini() {
        return mini::size_of(battery).min(&most);
    }
    if let Page::Sync(source) = page {
        let plan = battery.plan(source);
        return size(px(sync::width(&plan)), px(sync::height(&plan))).min(&most);
    }
    // 버즈가 없어도 변경사항이 들어갈 자리는 있어야 한다
    let cards = battery.cards().max(usize::from(battery.news()));
    let across = cards.clamp(2, IN_LINE) as f32;
    let down = cards.div_ceil(IN_LINE) as f32;
    let cards = if cards == 0 {
        56.
    } else {
        down * (CARD_HEIGHT + GAP) - GAP
    };
    let below = match page {
        Page::Device(..) => GAP + PANEL_HEIGHT,
        Page::Options => GAP + panel::OPTIONS_HEIGHT,
        _ => 0.,
    };
    let width = across * (CARD_WIDTH + GAP) - GAP + PAD * 2.;
    size(px(width + 2.), px(TITLE + PAD + cards + below + PAD + 2.)).min(&most)
}

/// 크기를 바꾸고, 화면 밖으로 넘치면 화면 끝에 맞춘다. 놓은 자리를 돌려준다.
/// 사람이 놓은 자리(`home`)는 작업 표시줄과 겹쳐도 그대로 둔다.
fn fit(window: &mut Window, wish: Bounds<Pixels>, home: bool, cx: &App) -> Point<Pixels> {
    window.resize(wish.size);
    let to = nearest(wish, cx).map_or(wish.origin, |display| {
        let screen = if home {
            display.bounds()
        } else {
            display.visible_bounds()
        };
        hold(wish, screen)
    });
    let Some(hwnd) = hwnd(window) else {
        return to;
    };
    // 보이지 않는 테두리만큼 어긋나지 않게, 지금 자리에서 얼마나 옮길지로 셈한다
    let now = window.bounds().origin;
    let scale = window.scale_factor();
    let real = |by: Pixels| (f32::from(by) * scale).round() as i32;
    let mut frame = RECT::default();
    // SAFETY: 살아 있는 창의 자리를 읽고 옮기기만 한다.
    unsafe {
        if GetWindowRect(hwnd, &mut frame).is_ok() {
            let _ = SetWindowPos(
                hwnd,
                None,
                frame.left + real(to.x - now.x),
                frame.top + real(to.y - now.y),
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    to
}

fn hwnd(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut c_void)),
        _ => None,
    }
}

fn palette(window: &Window) -> &'static Palette {
    match window.appearance() {
        WindowAppearance::Light | WindowAppearance::VibrantLight => &parts::LIGHT,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => &parts::DARK,
    }
}

/// 둥근 모서리와 테두리를 Windows에 맡긴다. 직접 둥글게 그리면 모서리 밖으로 흰 바탕이 비친다.
fn frame(window: &Window) {
    let Some(hwnd) = hwnd(window) else { return };
    let [_, red, green, blue] = palette(window).line.to_be_bytes();
    let line = u32::from_be_bytes([0, blue, green, red]);
    let round = DWMWCP_ROUND;
    // SAFETY: 살아 있는 창의 핸들이고 값의 주소와 크기가 맞는다. Windows 10에서는 오류만 돌아온다.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const round).cast(),
            size_of_val(&round) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&raw const line).cast(),
            size_of_val(&line) as u32,
        );
    }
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

impl View {
    fn new(
        battery: Entity<Battery>,
        home: Bounds<Pixels>,
        placed: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe_in(&battery, window, |this, battery, window, cx| {
                // 보고 있던 동글이 빠졌으면 처음 화면으로
                if let Page::Device(id, _) | Page::Sync(id) = &this.page
                    && !battery.read(cx).rows.iter().any(|r| r.usb_id == *id)
                {
                    return this.go(Page::Home, window, cx);
                }
                if let Page::Device(id, _) = this.page.clone() {
                    this.follow_levels(&id, window, cx);
                }
                this.fit(window, cx);
                cx.notify();
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    return;
                }
                // 다른 프로그램을 쓰는 동안 단축키가 멈춰 있지 않게 한다
                this.battery
                    .update(cx, |battery, cx| battery.record(None, cx));
                if this.menu.take().is_some() {
                    cx.notify();
                }
            }),
            cx.observe_window_appearance(window, |_, window, cx| {
                frame(window);
                cx.notify();
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                let origin = window.bounds().origin;
                // 프로그램이 옮긴 자리는 기억하지 않는다
                let off = origin - this.placed;
                if off.x.abs() <= px(1.) && off.y.abs() <= px(1.) {
                    return;
                }
                this.home = origin;
                this.placed = origin;
                this.battery.update(cx, |battery, _| battery.moved(origin));
            }),
        ];
        let fonts = cx.text_system().all_font_names();
        let nice = fonts.iter().any(|name| name == "Pretendard");
        let focus = cx.focus_handle();
        // 첫 안내도 Enter로 닫을 수 있게
        focus.focus(window, cx);
        Self {
            battery,
            size: home.size,
            page: Page::Home,
            tab: Tab::Sound,
            side: 0,
            options: Options::General,
            picking: None,
            skipped: BTreeSet::new(),
            hovered: None,
            opening: None,
            home: home.origin,
            placed,
            levels: Vec::new(),
            choosing: None,
            renaming: None,
            menu: None,
            pictures: BTreeMap::new(),
            font: if nice { "Pretendard" } else { "Malgun Gothic" }.into(),
            focus,
            _subscriptions: subscriptions,
        }
    }

    fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_renaming(cx);
        self.battery
            .update(cx, |battery, cx| battery.record(None, cx));
        self.choosing = None;
        self.picking = None;
        self.menu = None;
        let known = match (&self.page, &page) {
            (Page::Device(old, _), Page::Device(new, _)) => old == new,
            (Page::Sync(_), Page::Sync(_)) => true,
            (_, Page::Home | Page::Options) => true,
            _ => false,
        };
        self.opening = (!known).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(OPENING).await;
                let _ = this.update(cx, |this, cx| {
                    this.opening = None;
                    cx.notify();
                });
            })
        });
        if !matches!(self.page, Page::Sync(_)) {
            self.skipped.clear();
        }
        if let Page::Device(_, tab) = &page {
            self.tab = *tab;
        }
        match &page {
            Page::Device(id, _) => {
                let same = matches!(&self.page, Page::Device(old, _) if old == id);
                if !same {
                    self.prepare_levels(&id.clone(), window, cx);
                }
            }
            _ => self.levels.clear(),
        }
        // 클릭한 뒤 Esc가 이 창에 오도록
        self.focus.focus(window, cx);
        self.page = page;
        self.fit(window, cx);
        cx.notify();
    }

    /// 내용에 맞는 크기가 달라졌으면 창을 맞춘다.
    fn fit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = page_size(&self.page, self.battery.read(cx), max_size(cx));
        if wanted != self.size {
            self.size = wanted;
            let wish = Bounds::new(self.home, wanted);
            let home = self.page == Page::Home || self.battery.read(cx).mini();
            self.placed = fit(window, wish, home, cx);
        }
    }

    /// 오른쪽 클릭하면 메뉴를 연다. `usb_id`가 있으면 그 버즈의 메뉴다.
    fn right_click(&self, usb_id: Option<&str>, cx: &mut Context<Self>) -> OnMouseDown {
        let usb_id = usb_id.map(str::to_owned);
        Box::new(
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.open_menu(event.position, usb_id.clone(), window, cx);
            }),
        )
    }

    fn draw_title(&self, colors: &Palette, cx: &mut Context<Self>) -> Div {
        let rows = &self.battery.read(cx).rows;
        // 지금 쓰고 있는 버즈를 기준으로 먼저 고른다
        let first = rows.iter().find(|r| r.linked).or(rows.first());
        let source = first.filter(|_| rows.len() > 1).map(|r| r.usb_id.clone());
        let syncing = matches!(self.page, Page::Sync(_));
        let look = |on: bool| if on { Look::Primary } else { Look::Ghost };
        let mut title = div()
            .h(px(TITLE))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(PAD + 4.))
            .pr(px(PAD))
            .border_b_1()
            .border_color(rgb(colors.line))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if syncing {
                        "설정 동기화"
                    } else {
                        "INZONE Desk"
                    }),
            );
        if let Some(source) = source.filter(|_| !syncing) {
            title = title.child(
                icon_button("sync", "copy", "설정 동기화", Look::Ghost, colors).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.go(Page::Sync(source.clone()), window, cx);
                    }),
                ),
            );
        }
        let fresh = match &self.battery.read(cx).update {
            Update::Available(release) => Some(&release.version),
            Update::Ready(version) => Some(version),
            _ => None,
        };
        if let Some(version) = fresh.filter(|_| !syncing) {
            let name = format!("새 버전 {version}");
            title = title.child(
                icon_button("fresh", "download", name, Look::Primary, colors).on_click(
                    cx.listener(|this, _, window, cx| this.go(Page::Options, window, cx)),
                ),
            );
        }
        if !syncing {
            let open = self.page == Page::Options;
            let to = if open { Page::Home } else { Page::Options };
            title = title.child(
                icon_button("options", "settings-2", "옵션", look(open), colors).on_click(
                    cx.listener(move |this, _, window, cx| this.go(to.clone(), window, cx)),
                ),
            );
        }
        if !syncing {
            let name = "작은 창으로";
            title = title.child(
                icon_button("mini", "picture-in-picture-2", name, Look::Ghost, colors).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.go(Page::Home, window, cx);
                        let messages = this.battery.read(cx).messages();
                        let _ = messages.try_send(Message::Menu(MenuAction::Mini(true)));
                    }),
                ),
            );
        }
        let messages = self.battery.read(cx).messages().clone();
        title.child(
            icon_button("hide", "minus", "창 숨기기", Look::Ghost, colors).on_click(
                move |_, _, _| {
                    let _ = messages.try_send(Message::Toggle);
                },
            ),
        )
    }

    fn draw_card(&mut self, row: &Row, colors: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = matches!(&self.page, Page::Device(id, _) if *id == row.usb_id);
        let picture = self
            .pictures
            .entry((row.color.id, colors.text))
            .or_insert_with(|| parts::buds(row.color, colors.text))
            .clone();
        let to = if open {
            Page::Home
        } else {
            Page::Device(row.usb_id.clone(), self.tab)
        };
        let case = row.case.percent.map(|percent| {
            let charging = if row.case.charging {
                ", 충전 중"
            } else {
                ""
            };
            let text = format!("케이스 {percent}%{charging}");
            let picture = if row.case.charging {
                icons::icon("battery-charging", 18., colors.charging)
            } else {
                icons::icon("case", 18., colors.muted)
            };
            div()
                .id("case")
                .flex()
                .items_center()
                .gap(px(6.))
                .tooltip(tip(text, colors))
                .child(picture)
                .child(format!("{percent}%"))
        });
        let color = if row.linked {
            colors.accent
        } else {
            colors.muted
        };
        let status = match icons::of_status(&row.status) {
            "loader" => parts::spinner(18., color, cx),
            picture => icons::icon(picture, 18., color),
        };
        let muted = || {
            div()
                .text_size(px(13.))
                .text_color(rgb(colors.muted))
                .whitespace_nowrap()
        };
        let raised = colors.inset;
        let id = row.usb_id.clone();
        let lifted = open || self.hovered.as_ref() == Some(&id);
        let mut card = parts::panel(colors)
            .id(SharedString::from(row.usb_id.clone()))
            .occlude()
            .w(px(CARD_WIDTH))
            .h(px(CARD_HEIGHT))
            .flex_grow(1.)
            .p(px(18.))
            .flex()
            .flex_col()
            .cursor_pointer()
            .hover(move |card| card.bg(rgb(raised)))
            .on_mouse_down(MouseButton::Right, self.right_click(Some(&row.usb_id), cx))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over {
                    this.hovered = Some(id.clone());
                } else if this.hovered.as_ref() == Some(&id) {
                    this.hovered = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.go(to.clone(), window, cx)));
        if open {
            card = card
                .border_color(rgba((colors.accent << 8) | 0x80))
                .bg(rgb(colors.inset));
        }
        card.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .line_height(px(24.))
                .child(tile(status, colors).size(px(38.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(17.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(row.name.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .line_height(px(18.))
                                .child(
                                    muted()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(rgb(color))
                                        .child(row.status.clone()),
                                )
                                .child(muted().flex_none().children(case)),
                        ),
                ),
        )
        .child(
            div().flex_1().flex().items_center().justify_center().child(
                img(picture)
                    .opacity(if row.linked || row.color.id == Color::UNKNOWN {
                        1.
                    } else {
                        0.75
                    })
                    .with_spring(
                        "lift",
                        SpringAnimation::new(parts::SNAP).to(lifted),
                        |buds, up| {
                            let grown = up.interpolate_clamped(1., 1.08);
                            buds.w(px(170. * grown)).h(px(109. * grown))
                        },
                    ),
            ),
        )
        .child(
            div().flex().gap(px(20.)).children(
                row.buds
                    .iter()
                    .map(|c| draw_bud(c, row.waiting, colors, cx)),
            ),
        )
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = palette(window);
        let battery = self.battery.read(cx);
        let rows = battery.rows.clone();
        let page = self.page.clone();
        // 열어 본 버즈, 없으면 지금 쓰는 버즈의 색을 따른다
        let shown = match &page {
            Page::Device(id, _) | Page::Sync(id) => rows.iter().find(|r| r.usb_id == *id),
            _ => rows.iter().find(|r| r.linked).or(rows.first()),
        };
        let base = colors;
        let colors = &base.tinted(shown.map(|r| r.color));
        let menu = self.menu.as_ref().map(|menu| {
            let row = rows.iter().find(|r| menu.is_for(&r.usb_id));
            row.map_or(*colors, |r| base.tinted(Some(r.color)))
        });
        let menu = menu.and_then(|colors| self.draw_menu(&colors, window, cx));
        let battery = self.battery.read(cx);
        let (untold, news, mini) = (battery.names_untold(), battery.news(), battery.mini());
        let notice = if untold {
            let names = battery.names_to_sync();
            Some(draw_notice(names, base, colors, cx))
        } else {
            news.then(|| draw_news(colors, cx))
        };
        let page = if mini {
            self.draw_mini(&rows, base, colors, cx)
        } else {
            self.draw_page(&page, &rows, base, colors, cx)
        };
        div()
            .id("battery")
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let battery = this.battery.read(cx);
                let (untold, news) = (battery.names_untold(), battery.news());
                if untold {
                    if event.keystroke.key == "enter" {
                        this.battery
                            .update(cx, |battery, cx| battery.sync_names(cx));
                    }
                    return;
                }
                if news {
                    if matches!(event.keystroke.key.as_str(), "enter" | "escape") {
                        this.battery
                            .update(cx, |battery, cx| battery.show_news(false, cx));
                    }
                    return;
                }
                if this.battery.read(cx).recording.is_some() {
                    cx.stop_propagation();
                    return this.battery.update(cx, |battery, cx| {
                        match event.keystroke.key.as_str() {
                            "escape" => battery.record(None, cx),
                            _ => battery.recorded(&event.keystroke, cx),
                        }
                    });
                }
                if event.keystroke.key != "escape" {
                    return;
                }
                // 이름을 고치는 중이면 그것만 그만둔다
                if this.menu.take().is_some() || this.renaming.take().is_some() {
                    cx.notify();
                } else {
                    this.go(Page::Home, window, cx);
                }
            }))
            .size_full()
            .bg(rgb(colors.back))
            .text_color(rgb(colors.text))
            .text_size(px(14.))
            .font_family(self.font.clone())
            .child(page)
            .children(menu)
            .children(notice)
    }
}

impl View {
    fn draw_page(
        &mut self,
        page: &Page,
        rows: &[Row],
        base: &Palette,
        colors: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let drawn = div()
            .id("page")
            .size_full()
            .flex()
            .flex_col()
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Right, self.right_click(None, cx))
            .child(self.draw_title(colors, cx));
        let mut body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .p(px(PAD));
        if let Page::Sync(source) = page {
            let plan = self.battery.read(cx).plan(source);
            let sync = self.draw_sync(source, &plan, colors, cx).relative();
            return drawn.child(body.child(parts::enter("sync in", sync)));
        }
        let (scanned, places) = {
            let battery = self.battery.read(cx);
            (battery.scanned, battery.cards())
        };
        // 화면보다 버즈가 많을 때만 카드끼리 스크롤된다
        let mut cards = div()
            .id("cards")
            .min_h(px(if places == 0 { 0. } else { 180. }))
            .overflow_y_scroll()
            .flex()
            .flex_wrap()
            .gap(px(GAP));
        if !scanned {
            for place in 0..places {
                cards = cards.child(empty_card(place, colors, cx));
            }
        } else if rows.is_empty() {
            let text = "INZONE Buds USB 동글을 꽂으면 여기에 배터리가 표시됩니다.";
            cards = cards.child(div().h(px(56.)).px(px(4.)).child(text));
        }
        for row in rows {
            cards = cards.child(self.draw_card(row, &base.tinted(Some(row.color)), cx));
        }
        body = body.child(cards);
        match page {
            Page::Device(id, tab) => {
                if let Some(row) = rows.iter().find(|r| r.usb_id == *id) {
                    let panel = self.draw_device(row, *tab, colors, cx);
                    let panel = panel.relative().h(px(PANEL_HEIGHT)).min_h(px(240.));
                    let key = SharedString::from(format!("panel {id}"));
                    body = body.child(parts::enter(key, panel));
                }
            }
            Page::Options => {
                let options = self.draw_options(colors, cx).relative().min_h(px(240.));
                body = body.child(parts::enter("options in", options));
            }
            Page::Home | Page::Sync(_) => {}
        }
        drawn.child(body)
    }
}

/// 처음 켰을 때 한 번 나오는 안내. 확인하기 전에는 뒤의 화면을 누를 수 없다.
fn draw_notice(
    names: Vec<(Color, String, Option<String>)>,
    base: &Palette,
    colors: &Palette,
    cx: &mut Context<View>,
) -> Div {
    let names = names.into_iter().map(|(color, name, was)| {
        let colors = base.tinted(Some(color));
        let was = was.map(|before| {
            let was = div().text_size(px(13.)).text_color(rgb(colors.muted));
            was.truncate().child(format!("지금 Windows 이름: {before}"))
        });
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(parts::tile(
                icons::icon("headphones", 18., colors.accent),
                &colors,
            ))
            .child(
                div()
                    .min_w_0()
                    .line_height(px(20.))
                    .child(div().truncate().child(name))
                    .children(was),
            )
    });
    let confirm = cx.listener(|this, _: &ClickEvent, _, cx| {
        this.battery
            .update(cx, |battery, cx| battery.sync_names(cx));
    });
    let card = notice_card("기본 이름과 Windows 이름이 동기화됩니다", colors)
        .child(
            div()
                .line_height(px(21.))
                .text_color(rgb(colors.muted))
                .child(div().child("확인을 누르면 Windows 소리 장치 이름이 이렇게 됩니다."))
                .child(div().child("나중에 여기서 이름을 바꿔도 같이 바뀝니다.")),
        )
        .child(
            div()
                .id("notice names")
                .max_h(px(150.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(names),
        )
        .child(div().flex().justify_end().child(
            parts::button("notice ok", "확인", parts::Look::Primary, colors).on_click(confirm),
        ));
    cover(card)
}

/// 새 버전으로 바뀐 뒤 달라진 점
fn draw_news(colors: &Palette, cx: &mut Context<View>) -> Div {
    let close = cx.listener(|this, _: &ClickEvent, _, cx| {
        this.battery
            .update(cx, |battery, cx| battery.show_news(false, cx));
    });
    let lines = news::of(update::VERSION)
        .into_iter()
        .map(|line| match line {
            news::Line::Title(title) => div()
                .mt(px(4.))
                .text_size(px(13.))
                .text_color(rgb(colors.muted))
                .child(title),
            news::Line::Item(name, about) => div()
                .flex()
                .gap(px(9.))
                .line_height(px(20.))
                .child(
                    div()
                        .flex_none()
                        .mt(px(7.))
                        .size(px(6.))
                        .rounded_full()
                        .bg(rgb(colors.accent)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .children(name.map(|n| div().font_weight(FontWeight::MEDIUM).child(n)))
                        .child(div().text_color(rgb(colors.muted)).child(about)),
                ),
        });
    let title = format!("{} 버전에서 달라진 점", update::VERSION);
    let card = notice_card(title, colors)
        .max_w(px(480.))
        .child(
            div()
                .id("news")
                .max_h(px(212.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(lines),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .child(parts::button("news ok", "확인", Look::Primary, colors).on_click(close)),
        );
    cover(card)
}

fn notice_card(title: impl Into<SharedString>, colors: &Palette) -> Div {
    parts::panel(colors)
        .relative()
        .w_full()
        .max_w(px(400.))
        .p(px(18.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
}

/// 창 전체를 덮고 가운데에 안내를 놓는다.
fn cover(card: Div) -> Div {
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .p(px(PAD))
        .bg(rgba(0x0000_0099))
        .child(parts::enter("notice in", card))
}

/// 동글을 처음 찾는 동안 카드가 놓일 자리
fn empty_card(place: usize, colors: &Palette, cx: &App) -> Div {
    let bone = |name: &'static str, width: f32, height: f32| {
        parts::bone((name, place), px(width), height, colors)
    };
    let side = |name: &'static str, bar: &'static str| {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(bone(name, 72., 24.))
            .child(parts::bone((bar, place), relative(1.), 6., colors))
            .child(div().h(px(18.)))
    };
    parts::panel(colors)
        .w(px(CARD_WIDTH))
        .h(px(CARD_HEIGHT))
        .flex_grow(1.)
        .p(px(18.))
        .flex()
        .flex_col()
        .child(div().text_color(rgb(colors.muted)).child(parts::busy(
            "버즈를 찾는 중",
            18.,
            colors.muted,
            cx,
        )))
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(18.))
                .child(bone("left bud", 62., 84.))
                .child(bone("right bud", 62., 84.)),
        )
        .child(
            div()
                .flex()
                .gap(px(20.))
                .child(side("left", "left bar"))
                .child(side("right", "right bar")),
        )
}

fn draw_bud(cell: &Cell, waiting: bool, colors: &Palette, cx: &App) -> Div {
    // 첫 대답 전이면 전에 알던 값을 흐리게 두고 확인 중임을 알린다
    let waiting = waiting && !cell.live;
    let percent = match cell.percent {
        Some(percent) if cell.estimated => format!("약 {percent}%"),
        Some(percent) => format!("{percent}%"),
        None => "–".into(),
    };
    let bar = match cell.percent.unwrap_or(0) {
        _ if !cell.live => colors.edge,
        _ if cell.charging => colors.charging,
        0..=15 => colors.empty,
        16..=30 => colors.low,
        _ => colors.accent,
    };
    let filled = f32::from(cell.percent.unwrap_or(0)) / 100.;
    let muted = || {
        div()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(rgb(colors.muted))
            .whitespace_nowrap()
    };
    let letter = if cell.part == "왼쪽" { "L" } else { "R" };
    // 버즈에 적힌 글자와 같다
    let side = tile(letter, colors)
        .size(px(22.))
        .rounded(px(6.))
        .text_size(px(12.))
        .id(cell.part)
        .tooltip(tip(cell.part, colors));
    let note = (!cell.note.is_empty()).then(|| {
        let picture = match cell.note.as_str() {
            "확인 중" => parts::spinner(15., colors.muted, cx),
            "충전 중" | "충전 예상" => icons::icon("battery-charging", 16., colors.charging),
            "꺼짐" => icons::icon("power-off", 15., colors.muted),
            _ => icons::icon("hourglass", 15., colors.muted),
        };
        muted()
            .mt(px(6.))
            .flex()
            .items_center()
            .gap(px(5.))
            .child(picture)
            .child(cell.note.clone())
    });
    let number = if cell.live { colors.text } else { colors.muted };
    let key = |name: &str| SharedString::from(format!("{} {name}", cell.part));
    let bar = if waiting {
        parts::bone(key("wait"), relative(1.), 6., colors).into_any_element()
    } else {
        let fill = div().h_full().rounded_full().bg(rgb(bar)).with_spring(
            key("fill"),
            SpringAnimation::new(parts::SNAP).to(filled).from(0.),
            |fill, at| fill.w(relative(at.clamp(0., 1.))),
        );
        div()
            .h(px(6.))
            .rounded_full()
            .bg(rgb(colors.track))
            .child(fill)
            .into_any_element()
    };
    let percent = if waiting && cell.percent.is_none() {
        parts::bone(key("number"), px(64.), 22., colors).into_any_element()
    } else {
        percent.into_any_element()
    };
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(34.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(side)
                .child(
                    div()
                        .line_height(px(34.))
                        .text_size(px(if cell.estimated { 20. } else { 26. }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(number))
                        .whitespace_nowrap()
                        .child(percent),
                ),
        )
        .child(bar)
        .children(note)
}

#[cfg(test)]
mod tests {
    // 전부 가져오면 GPUI의 #[test]가 표준 것을 가린다
    use super::hold;
    use gpui_kit::{Bounds, Point, point, px, size};

    #[test]
    fn pulls_the_window_back_only_as_far_as_the_edge() {
        let area =
            |x: f32, y: f32, w: f32, h: f32| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        let held = |x, y| hold(area(x, y, 630., 370.), area(-1080., 0., 1080., 1920.));
        assert_eq!(held(-900., 100.), point(px(-900.), px(100.)));
        assert_eq!(held(-1300., 100.), point(px(-1080.), px(100.)));
        assert_eq!(held(-200., 1900.), point(px(-630.), px(1550.)));
        // 화면보다 크면 왼쪽 위를 보여 준다
        let big = hold(area(5., 5., 200., 200.), area(0., 0., 100., 100.));
        assert_eq!(big, Point::default());
    }
}
