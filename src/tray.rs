//! 작업 표시줄 아이콘과 메뉴

use crate::app::{MenuAction, Message};
use crate::store::Saved;
use anyhow::{Context as _, Result};
use async_channel::Sender;
use std::sync::Arc;
use tray_icon::menu::{CheckMenuItem, ContextMenu, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "InzoneBattery";

pub struct Tray {
    icon: TrayIcon,
    menu: Menu,
    toggle: MenuItem,
    on_top: CheckMenuItem,
    auto_switch: CheckMenuItem,
    autostart: CheckMenuItem,
    quit: MenuItem,
}

impl Tray {
    /// 메뉴와 아이콘의 클릭은 `messages`로 온다. 메뉴는 `clicked`로 풀어 읽는다.
    pub fn new(
        saved: &Saved,
        messages: Sender<Message>,
        clicks: Sender<MenuEvent>,
    ) -> Result<Self> {
        let toggle = MenuItem::new("배터리 창 보이기/숨기기", true, None);
        let on_top = CheckMenuItem::new("항상 위에 표시", true, saved.on_top, None);
        let auto_switch = CheckMenuItem::new(
            "연결된 버즈로 소리 자동 전환",
            true,
            saved.auto_switch,
            None,
        );
        let autostart = CheckMenuItem::new("Windows 시작 시 실행", true, autostarts(), None);
        let quit = MenuItem::new("종료", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &toggle,
            &on_top,
            &auto_switch,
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
            .with_icon(picture()?)
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            icon,
            menu,
            toggle,
            on_top,
            auto_switch,
            autostart,
            quit,
        })
    }

    pub fn clicked(&self, event: &MenuEvent) -> Option<MenuAction> {
        let id = event.id();
        if id == self.toggle.id() {
            Some(MenuAction::Toggle)
        } else if id == self.on_top.id() {
            Some(MenuAction::OnTop(self.on_top.is_checked()))
        } else if id == self.auto_switch.id() {
            Some(MenuAction::AutoSwitch(self.auto_switch.is_checked()))
        } else if id == self.autostart.id() {
            Some(MenuAction::Autostart(self.autostart.is_checked()))
        } else {
            (id == self.quit.id()).then_some(MenuAction::Quit)
        }
    }

    pub fn set_tooltip(&self, text: &str) {
        let text: String = text.chars().take(120).collect();
        let _ = self.icon.set_tooltip(Some(text));
    }

    pub fn set_autostart(&self, on: bool) {
        // 실패하면 체크를 실제 상태로 되돌린다
        let _ = write_autostart(on);
        self.autostart.set_checked(autostarts());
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

fn autostarts() -> bool {
    windows_registry::CURRENT_USER
        .open(RUN_KEY)
        .is_ok_and(|key| key.get_string(RUN_NAME).is_ok())
}

fn write_autostart(on: bool) -> Result<()> {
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
fn picture() -> Result<Icon> {
    const SIDE: usize = 32;
    let mut pixels = vec![0; SIDE * SIDE * 4];
    for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % SIDE, i / SIDE);
        let inside = [3, 18].into_iter().any(|left| {
            let body = (left..left + 11).contains(&x) && (6..30).contains(&y);
            let tip = (left + 3..left + 8).contains(&x) && (2..6).contains(&y);
            body || tip
        });
        if inside {
            pixel.copy_from_slice(&[76, 201, 133, 255]);
        }
    }
    Ok(Icon::from_rgba(pixels, SIDE as u32, SIDE as u32)?)
}
