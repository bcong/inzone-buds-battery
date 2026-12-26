//! 소니 INZONE Buds 여러 대의 배터리와 설정을 동시에 보여 주는 작은 창.
//! 버즈에는 읽기 요청을 보내고, 설정은 사용자가 바꾸거나 정해 둔 때에만 바꾼다.
// 배포 빌드에서는 콘솔 창을 띄우지 않는다.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod deck;
mod dongles;
mod drain;
mod games;
mod history;
mod monitor;
mod news;
mod protocol;
mod settings;
mod shortcuts;
mod store;
mod tray;
mod update;
mod view;

use app::{Battery, MenuAction, Message};
use gpui_kit::*;
use tray::Tray;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
use windows_core::{Owned, PCWSTR, w};

fn main() {
    update::finish();
    let Some(show_again) = first_instance() else {
        return; // 이미 떠 있는 쪽이 창을 보여 준다
    };
    tray::move_autostart();
    gpui_kit::application()
        .with_assets(view::Icons)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);
            let (sender, messages) = async_channel::unbounded();
            let (clicks, clicked) = async_channel::unbounded();
            let again = sender.clone();
            std::thread::spawn(move || {
                let event = show_again;
                // SAFETY: 이벤트 핸들은 이 스레드가 갖고 있어 기다리는 동안 닫히지 않는다.
                while unsafe { WaitForSingleObject(HANDLE(event as *mut _), INFINITE) }.0 == 0 {
                    if again.send_blocking(Message::Show).is_err() {
                        break;
                    }
                }
            });
            let battery = cx.new(|_| Battery::new(sender.clone()));
            let tray = match Tray::new(
                &battery.read(cx).saved,
                sender.clone(),
                clicks,
                battery.read(cx).main_color(),
                cx,
            ) {
                Ok(tray) => std::rc::Rc::new(tray),
                Err(error) => {
                    eprintln!("작업 표시줄 아이콘을 만들 수 없습니다: {error:#}");
                    return cx.quit();
                }
            };
            if !std::env::args().any(|a| a == update::HIDDEN) {
                battery.update(cx, |battery, cx| battery.show(cx));
            }

            let tooltip = tray.clone();
            cx.observe(&battery, move |battery, cx| {
                let battery = battery.read(cx);
                tooltip.set_tooltip(&battery.tooltip());
                tooltip.set_color(battery.main_color(), cx);
            })
            .detach();
            let menu = tray.clone();
            cx.spawn(async move |_| {
                while let Ok(event) = clicked.recv().await {
                    if let Some(action) = menu.clicked(&event) {
                        let _ = sender.try_send(Message::Menu(action));
                    }
                }
            })
            .detach();
            cx.spawn(async move |cx| {
                while let Ok(message) = messages.recv().await {
                    if matches!(message, Message::WindowMenu) {
                        // 메뉴가 떠 있는 동안 다른 일이 돌 수 있도록 앱을 빌리지 않은 채로 띄운다
                        tray.show_menu();
                        continue;
                    }
                    cx.update(|cx| handle(message, &battery, &tray, cx));
                }
            })
            .detach();
        });
}

fn handle(message: Message, battery: &Entity<Battery>, tray: &Tray, cx: &mut App) {
    let option = matches!(message, Message::Menu(_));
    battery.update(cx, |battery, cx| match message {
        Message::Scanned(found) => battery.scanned(found, cx),
        Message::Dongle(session, event) => battery.received(session, event, cx),
        Message::Toggle | Message::Menu(MenuAction::Toggle) => battery.toggle(cx),
        Message::Show => battery.show(cx),
        Message::Update(update) => battery.updated(update, cx),
        Message::Playing(running) => battery.playing(running, cx),
        Message::Shortcut(id) => battery.shortcut(id, cx),
        Message::Deck(request, reply) => {
            let _ = reply.try_send(battery.deck(&request, cx));
        }
        Message::UpdateNow => battery.update_now(cx),
        Message::UpdateDue => battery.update_due(cx),
        Message::Notify { title, text, quiet } => tray.notify(&title, &text, quiet),
        Message::Menu(MenuAction::FullAlert(on)) => battery.set_full_alert(on),
        Message::Menu(MenuAction::AutoUpdate(on)) => battery.set_auto_update(on),
        Message::Menu(MenuAction::OnTop(on)) => battery.set_on_top(on, cx),
        Message::Menu(MenuAction::Mini(on)) => battery.set_mini(on, cx),
        Message::Menu(MenuAction::AutoSwitch(on)) => battery.set_auto_switch(on),
        Message::Menu(MenuAction::Autostart(on)) => {
            // 실패하면 아래에서 체크가 실제 상태로 돌아온다
            let _ = tray::write_autostart(on);
        }
        Message::Menu(MenuAction::Quit) => {
            battery.saved.save();
            cx.quit();
        }
        Message::WindowMenu => {}
    });
    if option {
        tray.show_state(&battery.read(cx).saved);
        battery.update(cx, |_, cx| cx.notify());
    }
}

/// 처음 켠 것이면 "다시 켰음"을 알리는 이벤트 핸들을 준다. 이미 떠 있으면 그쪽에 알리고 `None`.
fn first_instance() -> Option<isize> {
    // 개발용 빌드는 쓰고 있는 프로그램과 따로 뜬다
    const NAME: PCWSTR = if cfg!(debug_assertions) {
        w!("InzoneDesk.Debug")
    } else {
        w!("InzoneDesk.Show")
    };
    // SAFETY: 이름 있는 이벤트를 만들거나 연다. 처음이면 프로그램이 끝날 때까지 일부러 닫지 않는다.
    unsafe {
        let event = CreateEventW(None, false, false, NAME).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = SetEvent(*Owned::new(event));
            return None;
        }
        Some(event.0 as isize)
    }
}
