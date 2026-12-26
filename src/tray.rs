//! 작업 표시줄 아이콘과 메뉴

use crate::app::{Color, MenuAction, Message};
use crate::store::Saved;
use anyhow::{Context as _, Result};
use async_channel::Sender;
use gpui_kit::App;
use std::cell::Cell;
use std::sync::Arc;
use tray_icon::menu::{CheckMenuItem, ContextMenu, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    NIF_INFO, NIIF_INFO, NIIF_NOSOUND, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "InzoneDesk";
/// 1.2까지 쓰던 이름
const OLD_RUN_NAME: &str = "InzoneBattery";

pub struct Tray {
    icon: TrayIcon,
    menu: Menu,
    toggle: MenuItem,
    on_top: CheckMenuItem,
    mini: CheckMenuItem,
    auto_switch: CheckMenuItem,
    full_alert: CheckMenuItem,
    auto_update: CheckMenuItem,
    autostart: CheckMenuItem,
    quit: MenuItem,
    /// 지금 아이콘의 색 번호
    color: Cell<u8>,
}

impl Tray {
    /// 메뉴와 아이콘의 클릭은 `messages`로 온다. 메뉴는 `clicked`로 풀어 읽는다.
    pub fn new(
        saved: &Saved,
        messages: Sender<Message>,
        clicks: Sender<MenuEvent>,
        color: Color,
        cx: &App,
    ) -> Result<Self> {
        let toggle = MenuItem::new("배터리 창 보이기/숨기기", true, None);
        let on_top = CheckMenuItem::new("항상 위에 표시", true, saved.on_top, None);
        let mini = CheckMenuItem::new("작은 창", true, saved.mini, None);
        let auto_switch = CheckMenuItem::new(
            "연결된 버즈로 소리 자동 전환",
            true,
            saved.auto_switch,
            None,
        );
        let full_alert = CheckMenuItem::new("충전 완료 알림", true, saved.full_alert, None);
        let auto_update = CheckMenuItem::new("자동 업데이트", true, saved.auto_update, None);
        let autostart = CheckMenuItem::new("Windows 시작 시 실행", true, autostarts(), None);
        let quit = MenuItem::new("종료", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &toggle,
            &on_top,
            &mini,
            &auto_switch,
            &full_alert,
            &auto_update,
            &autostart,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            let _ = clicks.try_send(event);
        })));
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = messages.try_send(Message::Toggle);
            }
        }));
        let icon = TrayIconBuilder::new()
            .with_icon(picture(color, cx)?)
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            icon,
            menu,
            toggle,
            on_top,
            mini,
            auto_switch,
            full_alert,
            auto_update,
            autostart,
            quit,
            color: Cell::new(color.id),
        })
    }

    pub fn clicked(&self, event: &MenuEvent) -> Option<MenuAction> {
        let id = event.id();
        if id == self.toggle.id() {
            Some(MenuAction::Toggle)
        } else if id == self.full_alert.id() {
            Some(MenuAction::FullAlert(self.full_alert.is_checked()))
        } else if id == self.auto_update.id() {
            Some(MenuAction::AutoUpdate(self.auto_update.is_checked()))
        } else if id == self.on_top.id() {
            Some(MenuAction::OnTop(self.on_top.is_checked()))
        } else if id == self.mini.id() {
            Some(MenuAction::Mini(self.mini.is_checked()))
        } else if id == self.auto_switch.id() {
            Some(MenuAction::AutoSwitch(self.auto_switch.is_checked()))
        } else if id == self.autostart.id() {
            Some(MenuAction::Autostart(self.autostart.is_checked()))
        } else {
            (id == self.quit.id()).then_some(MenuAction::Quit)
        }
    }

    /// 지금 쓰는 버즈의 색으로 아이콘을 다시 그린다.
    pub fn set_color(&self, color: Color, cx: &App) {
        if self.color.replace(color.id) != color.id
            && let Ok(icon) = picture(color, cx)
        {
            let _ = self.icon.set_icon(Some(icon));
        }
    }

    pub fn set_tooltip(&self, text: &str) {
        let text: String = text.chars().take(120).collect();
        let _ = self.icon.set_tooltip(Some(text));
    }

    /// 창에서 바꾼 옵션을 메뉴의 체크에도 맞춘다.
    pub fn show_state(&self, saved: &Saved) {
        self.on_top.set_checked(saved.on_top);
        self.mini.set_checked(saved.mini);
        self.auto_switch.set_checked(saved.auto_switch);
        self.full_alert.set_checked(saved.full_alert);
        self.auto_update.set_checked(saved.auto_update);
        self.autostart.set_checked(autostarts());
    }

    /// Windows 알림을 띄운다. 알림을 꺼 둔 PC에서는 조용히 지나간다.
    pub fn notify(&self, title: &str, text: &str, quiet: bool) {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: HWND(self.icon.window_handle()),
            uFlags: NIF_INFO,
            dwInfoFlags: if quiet {
                NIIF_INFO | NIIF_NOSOUND
            } else {
                NIIF_INFO
            },
            ..Default::default()
        };
        copy_text(&mut data.szInfoTitle, title);
        copy_text(&mut data.szInfo, text);
        // tray-icon은 아이콘 번호를 알려 주지 않지만 1부터 차례로 매기고, 이 창의 아이콘은 하나뿐이다
        let shown = (1..=8).any(|id| {
            data.uID = id;
            // SAFETY: 이 아이콘이 가진 살아 있는 창이고, 구조체는 호출 동안 살아 있다.
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool()
        });
        if !shown {
            eprintln!("알림을 띄우지 못했습니다: {title} / {text}");
        }
    }

    /// 마우스 자리에 메뉴를 띄운다. 닫힐 때까지 돌아오지 않는다.
    pub fn show_menu(&self) {
        // SAFETY: 이 아이콘이 가진 살아 있는 창의 핸들이다.
        unsafe {
            self.menu
                .show_context_menu_for_hwnd(self.icon.window_handle() as isize, None);
        }
    }
}

/// 넘치면 자르고 끝은 늘 0으로 둔다.
fn copy_text(to: &mut [u16], text: &str) {
    let room = to.len() - 1;
    for (slot, unit) in to[..room].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
}

pub fn autostarts() -> bool {
    windows_registry::CURRENT_USER
        .open(RUN_KEY)
        .is_ok_and(|key| key.get_string(RUN_NAME).is_ok())
}

/// 옛 이름으로 켜 둔 자동 실행을 지금 실행 파일로 옮긴다.
pub fn move_autostart() {
    // 개발용 빌드가 쓰고 있는 프로그램의 자동 실행을 가져가지 않게 한다
    if cfg!(debug_assertions) {
        return;
    }
    let run = windows_registry::CURRENT_USER.create(RUN_KEY);
    if let Ok(key) = run
        && key.get_string(OLD_RUN_NAME).is_ok()
        && write_autostart(true).is_ok()
    {
        let _ = key.remove_value(OLD_RUN_NAME);
    }
}

pub fn write_autostart(on: bool) -> Result<()> {
    let key = windows_registry::CURRENT_USER.create(RUN_KEY)?;
    if on {
        let exe = std::env::current_exe()?;
        let exe = exe.to_str().context("실행 파일 경로를 읽을 수 없습니다")?;
        key.set_string(RUN_NAME, format!("\"{exe}\""))?;
    } else {
        key.remove_value(RUN_NAME)?;
    }
    Ok(())
}

/// 나란한 배터리 두 개
fn picture(color: Color, cx: &App) -> Result<Icon> {
    // SAFETY: 화면 설정을 읽기만 한다.
    let side = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
    let (pixels, side) =
        crate::view::app_icon(color, side, cx).context("아이콘을 그리지 못했습니다")?;
    Ok(Icon::from_rgba(pixels, side, side)?)
}
