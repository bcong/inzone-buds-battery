//! 동글들의 현재 상태를 모아 화면에 보일 줄을 만들고, 연결된 버즈로 소리를 돌리고, 설정을 맞춘다.

use crate::audio;
use crate::deck;
use crate::dongles::{self, Dongle};
use crate::drain::Reading;
use crate::games::{self, Game, Watched};
use crate::monitor::{self, Event};
use crate::news;
use crate::protocol::{Levels, Link, Reply};
use crate::settings::{self, Values, WINDOWS_VOLUME};
use crate::shortcuts::{self, Action, Shortcuts};
use crate::store::{Alert, Known, Saved};
use crate::update::{self, Release, Update};
use crate::view::{self, View};
use async_channel::Sender;
use gpui_kit::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{PoisonError, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

pub enum Message {
    Scanned(Vec<Dongle>),
    /// 몇 번째로 연 동글인지와 함께 온다. 다시 꽂은 뒤 늦게 온 옛 소식을 거른다.
    Dongle(u64, Event),
    Toggle,
    Show,
    /// 창에서 오른쪽 클릭
    WindowMenu,
    Menu(MenuAction),
    Update(Update),
    /// 업데이트 단추를 눌렀다
    UpdateNow,
    /// 스스로 업데이트를 볼 때가 됐다
    UpdateDue,
    Notify {
        title: String,
        text: String,
        /// 방금 한 일을 알릴 뿐이면 소리를 내지 않는다
        quiet: bool,
    },
    /// 정해 둔 게임 가운데 지금 켜진 것의 파일 이름
    Playing(BTreeSet<String>),
    /// 단축키를 눌렀다
    Shortcut(u32),
    /// Stream Deck 플러그인이 묻거나 시킨 일. 답은 바로 보낸다.
    Deck(deck::Request, mpsc::SyncSender<deck::State>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Toggle,
    FullAlert(bool),
    AutoUpdate(bool),
    OnTop(bool),
    Mini(bool),
    AutoSwitch(bool),
    Autostart(bool),
    Quit,
}

struct Connected {
    session: u64,
    dongle: Dongle,
    link: Option<Link>,
    now: Option<Levels>,
    checked: bool,
    changes: mpsc::Sender<Values>,
    /// 이번 연결에서 읽은 설정과 이미 써 달라고 보낸 설정
    fresh: BTreeSet<u8>,
    sent: BTreeSet<u8>,
    refused: BTreeSet<u8>,
    /// 케이스에 있는 이어폰이 다 찼는지. 케이스에 있는 것이 없으면 `None`.
    full: Option<bool>,
    /// 배터리가 부족하다고 이미 알린 쪽
    low: [bool; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub usb_id: String,
    pub name: String,
    /// 이름을 지우면 쓰는 제품 이름
    pub original: String,
    pub color: Color,
    /// 사용자가 색을 직접 골랐으면 참
    pub color_chosen: bool,
    pub status: String,
    pub buds: [Cell; 2],
    pub case: Cell,
    /// 설정이 아닌 정보의 이름과 값
    pub details: Vec<(&'static str, String)>,
    pub linked: bool,
    /// 아직 첫 대답을 기다리는 중
    pub waiting: bool,
    /// 설정을 맞추려고 기다리는 항목 수
    pub pending: usize,
}

/// 설정을 맞추기 전에 보여 줄 표
pub struct Plan {
    /// 기준이 먼저 온다
    pub columns: Vec<Column>,
    pub lines: Vec<PlanLine>,
}

pub struct Column {
    pub usb_id: String,
    pub name: String,
    pub linked: bool,
}

pub struct PlanLine {
    pub label: &'static str,
    /// 읽지 못했으면 `None`
    pub source: Option<String>,
    pub targets: Vec<PlanCell>,
}

pub struct PlanCell {
    pub now: Option<String>,
    pub changes: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub part: &'static str,
    pub percent: Option<u8>,
    /// 지금 값이면 참, 마지막으로 받아 둔 값이면 거짓
    pub live: bool,
    pub charging: bool,
    /// 케이스 안에서 충전됐다고 보고 셈한 값
    pub estimated: bool,
    pub note: String,
}

pub struct Battery {
    pub saved: Saved,
    pub rows: Vec<Row>,
    /// 동글을 한 번이라도 찾아 보았는지
    pub scanned: bool,
    pub update: Update,
    /// 받고 나면 바로 다시 켤지. 단추로 시작한 업데이트만 그렇다.
    restart: bool,
    pub shortcuts: Shortcuts,
    /// 새 키를 기다리는 단축키와, 방금 누른 키를 쓸 수 없는 이유
    pub recording: Option<(Action, Option<String>)>,
    /// 새 버전의 변경사항을 띄울지
    news: bool,
    watched: Watched,
    /// 켜져 있는 게임. 아직 확인하지 못했으면 `None`이고 그동안은 설정을 되돌리지 않는다.
    playing: Option<BTreeSet<String>>,
    /// 곧 띄울 알림. 잇따라 누르면 마지막 것만 띄운다.
    saying: BTreeMap<Alert, Task<()>>,
    /// Stream Deck 플러그인이 마지막으로 물어본 때
    deck_seen: Option<Instant>,
    connected: Vec<Connected>,
    sessions: u64,
    unsaved: bool,
    messages: Sender<Message>,
    window: Option<WindowHandle<View>>,
    opening: Option<Task<()>>,
}

impl Battery {
    pub fn new(messages: Sender<Message>) -> Self {
        let scanned = messages.clone();
        std::thread::spawn(move || {
            while scanned
                .send_blocking(Message::Scanned(dongles::find()))
                .is_ok()
            {
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        if update::enabled() {
            let due = messages.clone();
            std::thread::spawn(move || {
                // 켜자마자는 버즈를 찾느라 바쁘다
                std::thread::sleep(Duration::from_secs(5));
                while due.send_blocking(Message::UpdateDue).is_ok() {
                    std::thread::sleep(Duration::from_secs(6 * 60 * 60));
                }
            });
        }
        deck::listen(messages.clone());
        let mut saved = Saved::load();
        // 처음 쓰는 사람에게는 달라진 점이 없다
        let known = saved.seen.as_deref() == Some(update::VERSION);
        let news = !known && saved.names_told && !news::of(update::VERSION).is_empty();
        if !news && !known {
            saved.seen = Some(update::VERSION.into());
        }
        let watched = Watched::default();
        watch_games(&watched, &saved);
        games::watch(watched.clone(), messages.clone());
        let mut shortcuts = Shortcuts::new(messages.clone());
        shortcuts.start(&saved.shortcuts);
        Self {
            saved,
            rows: Vec::new(),
            scanned: false,
            update: Update::Idle,
            restart: false,
            shortcuts,
            recording: None,
            news,
            watched,
            playing: None,
            saying: BTreeMap::new(),
            deck_seen: None,
            connected: Vec::new(),
            sessions: 0,
            unsaved: false,
            messages,
            window: None,
            opening: None,
        }
    }

    pub fn messages(&self) -> &Sender<Message> {
        &self.messages
    }

    pub fn scanned(&mut self, found: Vec<Dongle>, cx: &mut Context<Self>) {
        // 이름이나 출력 장치만 바뀌었으면 연결은 그대로 두고 정보만 바꾼다
        self.connected
            .retain(|c| found.iter().any(|d| d.hid_path == c.dongle.hid_path));
        for dongle in found {
            match self
                .connected
                .iter_mut()
                .find(|c| c.dongle.hid_path == dongle.hid_path)
            {
                Some(known) => known.dongle = dongle,
                None => self.connect(dongle),
            }
        }
        for one in &self.connected {
            let volume = one.dongle.endpoint.as_deref().and_then(audio::volume);
            let known = self.saved.dongles.entry(one.dongle.usb_id.clone());
            if let Some(volume) = volume {
                let settings = &mut known.or_default().settings;
                let before = settings.insert(WINDOWS_VOLUME, vec![volume]);
                self.unsaved |= before != Some(vec![volume]);
            }
        }
        if std::mem::take(&mut self.unsaved) {
            self.saved.save();
        }
        if !std::mem::replace(&mut self.scanned, true) {
            cx.notify();
        }
        self.refresh(cx);
    }

    /// 보여 줄 카드 수. 처음 찾는 동안에는 전에 꽂혀 있던 만큼 자리를 잡아 둔다.
    pub fn cards(&self) -> usize {
        if self.scanned {
            self.rows.len()
        } else {
            self.saved.dongles.len().clamp(1, 4)
        }
    }

    fn connect(&mut self, dongle: Dongle) {
        // 처음 보는 동글은 기본 이름으로 시작한다
        if self.saved.names_told && !self.saved.dongles.contains_key(&dongle.usb_id) {
            let known = self.saved.dongles.entry(dongle.usb_id.clone());
            known.or_default().name = Some(String::new());
        }
        self.sessions += 1;
        let session = self.sessions;
        let messages = self.messages.clone();
        let changes = monitor::spawn(dongle.hid_path.clone(), move |event| {
            messages
                .send_blocking(Message::Dongle(session, event))
                .is_ok()
        });
        self.connected.push(Connected {
            session,
            dongle,
            link: None,
            now: None,
            checked: false,
            changes,
            fresh: BTreeSet::new(),
            sent: BTreeSet::new(),
            refused: BTreeSet::new(),
            full: None,
            low: [false; 2],
        });
    }

    pub fn received(&mut self, session: u64, event: Event, cx: &mut Context<Self>) {
        let Some(at) = self.connected.iter().position(|c| c.session == session) else {
            return;
        };
        let read = matches!(event, Event::Reply(Reply::Settings(_)));
        let one = &mut self.connected[at];
        let known = self
            .saved
            .dongles
            .entry(one.dongle.usb_id.clone())
            .or_default();
        match event {
            // 다음 확인 때 꽂혀 있으면 새로 연다
            Event::Gone => {
                self.connected.remove(at);
            }
            // 답을 한 번 놓쳤을 뿐일 수 있어, 끊겼는지는 동글이 알려 주는 연결 상태로만 정한다
            Event::Silent => one.checked = true,
            // 다음에 연결될 때 다시 해 본다
            Event::Refused(id) => {
                one.refused.insert(id);
            }
            Event::Reply(Reply::Model(model)) => {
                known.color = model.color.or(known.color);
                keep(&mut known.serials, model.serials);
                self.unsaved = true;
            }
            Event::Reply(Reply::Firmware(versions)) => {
                keep(&mut known.firmware, versions);
                self.unsaved = true;
            }
            Event::Reply(Reply::Settings(values)) => {
                one.fresh.extend(values.keys());
                known.settings.extend(values);
                one.apply(known);
                self.unsaved = true;
                cx.notify();
            }
            Event::Reply(Reply::Battery(levels)) => {
                one.now = Some(levels);
                one.checked = true;
                remember(known, levels);
                self.unsaved = true;
            }
            Event::Reply(Reply::Link(link)) => {
                let before = one.link.replace(link).map(Link::any);
                if !link.any() {
                    one.now = None;
                    one.fresh.clear();
                    one.sent.clear();
                    one.refused.clear();
                    one.checked = true;
                }
                if before != Some(link.any()) {
                    let endpoint = one.dongle.endpoint.clone();
                    self.follow(endpoint, before, link.any(), cx);
                }
            }
        }
        if read {
            self.follow_game(cx);
        }
        self.refresh(cx);
    }

    /// 버즈가 연결되거나 끊기면 Windows 기본 출력을 맞춘다.
    fn follow(
        &mut self,
        endpoint: Option<String>,
        before: Option<bool>,
        now: bool,
        cx: &mut Context<Self>,
    ) {
        // 막 켰을 때는 모든 동글이 첫 대답을 한 뒤에 판단한다
        let waiting = before.is_none() && self.connected.iter().any(|c| c.link.is_none());
        let Some(changed) = endpoint.filter(|_| self.saved.auto_switch && !waiting) else {
            return;
        };
        let buds = self.outputs();
        let current = audio::default_output();
        if let Some(target) = audio::target(&changed, before, now, &buds, current.as_deref()) {
            if audio::switch_to(&target, &buds).is_err() {
                return;
            }
            let one = |c: &&Connected| c.dongle.endpoint.as_ref() == Some(&target);
            if let Some(one) = self.connected.iter().find(one) {
                let name = self.name_of(&one.dongle.usb_id);
                let title = "소리 자동 전환".into();
                self.say(
                    Alert::Switch,
                    title,
                    format!("이제 {name}에서 소리가 나옵니다"),
                    cx,
                );
            }
        }
    }

    fn name_of(&self, usb_id: &str) -> String {
        full_name(self.rows.iter().find(|r| r.usb_id == usb_id))
    }

    /// 켜 둔 알림이면 띄운다. 음량을 여러 번 누를 때 알림이 쌓이지 않게 잠깐 모은다.
    fn say(&mut self, alert: Alert, title: String, text: String, cx: &mut Context<Self>) {
        if !self.saved.alerts.on(alert) {
            return;
        }
        let messages = self.messages.clone();
        let task = cx.background_spawn({
            let wait = cx.background_executor().timer(SETTLE);
            async move {
                wait.await;
                let quiet = true;
                let _ = messages.try_send(Message::Notify { title, text, quiet });
            }
        });
        self.saying.insert(alert, task);
    }

    pub fn set_alert(&mut self, alert: Alert, on: bool, cx: &mut Context<Self>) {
        self.saved.alerts.set(alert, on);
        if !on {
            self.saying.remove(&alert);
        }
        self.saved.save();
        cx.notify();
    }

    /// 버즈의 출력 장치마다 지금 연결돼 있는지
    fn outputs(&self) -> BTreeMap<String, bool> {
        let one = |c: &Connected| Some((c.dongle.endpoint.clone()?, c.linked()));
        self.connected.iter().filter_map(one).collect()
    }

    /// 안내를 확인하면 될 이름과 지금 Windows 이름(다를 때만). 앱에서 붙여 둔 이름은 그대로 살린다.
    pub fn names_to_sync(&self) -> Vec<(Color, String, Option<String>)> {
        let next = |(one, row): (&Connected, &Row)| {
            let known = self.saved.dongles.get(&one.dongle.usb_id);
            let name = known
                .and_then(|k| k.name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| row.original.clone());
            let was = one.dongle.sound_name.clone().filter(|was| *was != name);
            (row.color, name, was)
        };
        self.connected.iter().zip(&self.rows).map(next).collect()
    }

    /// 안내를 확인하면 기본 이름을 Windows 소리 장치에도 넣는다.
    pub fn sync_names(&mut self, cx: &mut Context<Self>) {
        self.saved.names_told = true;
        for one in &self.connected {
            let known = self.saved.dongles.entry(one.dongle.usb_id.clone());
            known.or_default().name.get_or_insert_default();
        }
        self.saved.save();
        self.refresh(cx);
        cx.notify();
    }

    /// 정해 둔 이름을 Windows 소리 장치에 넣는다. 장치가 꺼져 있으면 켜질 때까지 남겨 둔다.
    fn name_sounds(&mut self) {
        if !self.saved.names_told || rehearsing() {
            return;
        }
        let many = self.connected.len() > 1;
        let originals = self.originals();
        for (one, original) in self.connected.iter_mut().zip(originals) {
            let Some(known) = self.saved.dongles.get_mut(&one.dongle.usb_id) else {
                continue;
            };
            let Some(endpoint) = &one.dongle.endpoint else {
                continue;
            };
            let name = match &known.name {
                None => continue,
                // 색을 알아야 제품 이름이 정해진다
                Some(name) if name.is_empty() => {
                    if many && known.color.or(known.chosen_color).is_none() {
                        continue;
                    }
                    original
                }
                Some(name) => name.clone(),
            };
            if one.dongle.sound_name.as_ref() != Some(&name) {
                if audio::rename(endpoint, &name).is_err() {
                    continue;
                }
                one.dongle.sound_name = Some(name);
            }
            known.name = None;
            self.unsaved = true;
        }
    }

    /// 동글마다의 제품 이름. 번호가 이름 순서에 따라 바뀌지 않게 동글 ID 순서로 매긴다.
    fn originals(&self) -> Vec<String> {
        let mut order: Vec<usize> = (0..self.connected.len()).collect();
        order.sort_by_key(|at| &self.connected[*at].dongle.usb_id);
        let color_of = |at: &usize| {
            let known = self.saved.dongles.get(&self.connected[*at].dongle.usb_id);
            color(known.and_then(|k| k.color.or(k.chosen_color)))
        };
        let colors: Vec<Color> = order.iter().map(color_of).collect();
        let mut named: Vec<_> = order.into_iter().zip(original_names(&colors)).collect();
        named.sort();
        named.into_iter().map(|(_, name)| name).collect()
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.name_sounds();
        let output = audio::default_output();
        self.connected.sort_by_key(|c| {
            let name = c.dongle.sound_name.clone();
            (name.is_none(), name, c.dongle.usb_id.clone())
        });
        self.alert_when_full();
        self.alert_when_low();
        let nothing = Known::default();
        let known = |one: &Connected| {
            let known = self.saved.dongles.get(&one.dongle.usb_id);
            known.unwrap_or(&nothing)
        };
        let rows: Vec<Row> = self
            .connected
            .iter()
            .zip(self.originals())
            .map(|(one, original)| {
                let playing = output.is_some() && one.dongle.endpoint == output;
                row(one, known(one), original, playing)
            })
            .collect();
        if rows != self.rows {
            self.rows = rows;
            cx.notify();
        }
    }

    /// 지금 쓰는 버즈의 색. 없으면 첫 버즈의 색
    pub fn main_color(&self) -> Color {
        let row = self.rows.iter().find(|r| r.linked).or(self.rows.first());
        row.map_or(color(None), |r| r.color)
    }

    pub fn tooltip(&self) -> String {
        let line = |row: &Row| {
            let part = |c: &Cell| {
                let percent = c.percent.filter(|_| c.live || c.estimated)?;
                let about = if c.estimated { "약 " } else { "" };
                Some(format!("{} {about}{percent}%", c.part))
            };
            let parts: Vec<String> = row
                .buds
                .iter()
                .chain([&row.case])
                .filter_map(part)
                .collect();
            let text = if parts.is_empty() {
                row.status.clone()
            } else {
                parts.join(" ")
            };
            format!("{}: {text}", row.name)
        };
        let lines: Vec<String> = self.rows.iter().map(line).collect();
        if lines.is_empty() {
            "INZONE Buds 동글 없음".into()
        } else {
            lines.join("\n")
        }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        if self.window.is_some() || self.opening.is_some() {
            return;
        }
        let window = view::open(cx.entity(), self, cx);
        self.opening = Some(cx.spawn(async move |this, cx| {
            let window = window.await;
            let _ = this.update(cx, |battery, _| {
                battery.window = window.ok();
                battery.opening = None;
            });
        }));
    }

    /// 숨길 때는 창을 없애 그래픽 메모리를 돌려준다.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        match self.window.take() {
            Some(window) => {
                self.record(None, cx);
                let _ = window.update(cx, |_, window, _| window.remove_window());
                self.saved.save();
            }
            None => self.show(cx),
        }
    }

    pub fn set_on_top(&mut self, on: bool, cx: &mut Context<Self>) {
        self.saved.on_top = on;
        self.saved.save();
        if let Some(window) = self.window {
            let _ = window.update(cx, |_, window, _| view::set_on_top(window, on));
        }
    }

    pub fn set_auto_update(&mut self, on: bool) {
        self.saved.auto_update = on;
        self.saved.save();
        if on {
            let _ = self.messages.try_send(Message::UpdateDue);
        }
    }

    /// 자동 업데이트를 켜 두었으면 새 버전을 찾아 받아 둔다.
    pub fn update_due(&mut self, cx: &mut Context<Self>) {
        if !self.saved.auto_update {
            return;
        }
        match self.update {
            Update::Ready(_) => self.restart_unseen(cx),
            Update::Checking | Update::Installing(_) => {}
            Update::Idle | Update::Latest | Update::Available(_) | Update::Failed(_) => {
                self.look_for_update(cx);
            }
        }
    }

    /// 단추 하나로 지금 할 수 있는 다음 일을 한다: 찾기, 받아서 다시 켜기, 다시 켜기
    pub fn update_now(&mut self, cx: &mut Context<Self>) {
        match self.update.clone() {
            Update::Checking | Update::Installing(_) => {}
            Update::Idle | Update::Latest | Update::Failed(_) => self.look_for_update(cx),
            Update::Available(release) => {
                self.restart = true;
                self.install(release, cx);
            }
            Update::Ready(_) => self.restart_into_new(false, cx),
        }
    }

    pub fn updated(&mut self, update: Update, cx: &mut Context<Self>) {
        self.update = update;
        cx.notify();
        match self.update.clone() {
            Update::Available(release) => {
                let tried = self.saved.installed.as_ref() == Some(&release.version);
                if self.saved.auto_update && !tried {
                    self.install(release, cx);
                }
            }
            Update::Ready(version) => {
                self.saved.installed = Some(version.clone());
                self.saved.save();
                if self.restart {
                    self.restart_into_new(false, cx);
                } else if self.window.is_some() {
                    if !self.saved.alerts.on(Alert::Update) {
                        return;
                    }
                    let _ = self.messages.try_send(Message::Notify {
                        quiet: false,
                        title: format!("INZONE Desk {version} 준비됨"),
                        text: "다시 켜면 새 버전으로 바뀝니다.".into(),
                    });
                } else {
                    self.restart_unseen(cx);
                }
            }
            Update::Failed(_) => self.restart = false,
            Update::Idle | Update::Checking | Update::Latest | Update::Installing(_) => {}
        }
    }

    fn look_for_update(&mut self, cx: &mut Context<Self>) {
        self.update = Update::Checking;
        cx.notify();
        self.in_background(|| {
            Ok(match update::latest()? {
                Some(release) => Update::Available(release),
                None => Update::Latest,
            })
        });
    }

    fn install(&mut self, release: Release, cx: &mut Context<Self>) {
        self.update = Update::Installing(release.version.clone());
        cx.notify();
        self.in_background(move || {
            update::install(&release)?;
            Ok(Update::Ready(release.version))
        });
    }

    fn in_background(&self, work: impl FnOnce() -> anyhow::Result<Update> + Send + 'static) {
        let messages = self.messages.clone();
        std::thread::spawn(move || {
            let done = work().unwrap_or_else(|error| Update::Failed(error.to_string()));
            let _ = messages.send_blocking(Message::Update(done));
        });
    }

    /// 창을 숨겨 두었을 때만 방해 없이 다시 켠다.
    fn restart_unseen(&mut self, cx: &mut Context<Self>) {
        if self.window.is_none() && self.opening.is_none() {
            self.restart_into_new(true, cx);
        }
    }

    fn restart_into_new(&mut self, hidden: bool, cx: &mut Context<Self>) {
        self.saved.save();
        match update::start_new(hidden) {
            Ok(()) => cx.quit(),
            Err(_) => {
                self.update = Update::Failed("새 버전을 켤 수 없습니다".into());
                cx.notify();
            }
        }
    }

    /// 확인을 기다리는 안내가 없을 때만 작은 창으로 보인다.
    pub fn mini(&self) -> bool {
        self.saved.mini && !self.names_untold() && !self.news()
    }

    pub fn set_mini(&mut self, on: bool, cx: &mut Context<Self>) {
        self.record(None, cx);
        self.saved.mini = on;
        self.saved.save();
        self.show(cx);
        cx.notify();
    }

    /// 이름이 Windows와 동기화된다는 안내를 아직 확인하지 않았는지
    pub fn names_untold(&self) -> bool {
        self.scanned && !self.rows.is_empty() && !self.saved.names_told
    }

    /// 변경사항을 보여 줄 때인지
    pub fn news(&self) -> bool {
        self.news && !self.names_untold()
    }

    pub fn show_news(&mut self, on: bool, cx: &mut Context<Self>) {
        self.news = on;
        if !on {
            self.saved.seen = Some(update::VERSION.into());
            self.saved.save();
        }
        cx.notify();
    }

    pub fn playing(&mut self, running: BTreeSet<String>, cx: &mut Context<Self>) {
        self.playing = Some(running);
        self.follow_game(cx);
        cx.notify();
    }

    pub fn is_playing(&self, exe: &str) -> bool {
        self.playing.as_ref().is_some_and(|p| p.contains(exe))
    }

    /// 켜진 게임에 맞춰 연결된 버즈를 바꾸고, 게임이 끝났으면 되돌린다.
    fn follow_game(&mut self, cx: &mut Context<Self>) {
        let Some(running) = &self.playing else { return };
        let game = running.iter().find_map(|exe| self.saved.games.get(exe));
        let game = game.cloned();
        let linked: Vec<(String, Values)> = self
            .connected
            .iter()
            .filter(|c| c.linked())
            .map(|c| {
                // 이번 연결에서 읽은 값만 믿는다. 옛값을 기억하면 엉뚱한 값으로 되돌리게 된다.
                let mut values = self.values(&c.dongle.usb_id);
                values.retain(|id, _| c.fresh.contains(id));
                (c.dongle.usb_id.clone(), values)
            })
            .collect();
        let mut changed = false;
        for (usb_id, values) in linked {
            let known = self.saved.dongles.entry(usb_id.clone()).or_default();
            let changes = games::follow(game.as_ref(), &values, &mut known.borrowed);
            for (id, value) in changes {
                self.change(&usb_id, id, value, cx);
                changed = true;
            }
        }
        self.unsaved = true;
        if changed {
            let (title, text) = match game {
                Some(game) => (game.name, "게임에 맞춰 버즈 설정을 바꿨습니다"),
                None => ("게임 설정 끝".into(), "버즈 설정을 원래대로 돌렸습니다"),
            };
            self.say(Alert::Game, title, text.into(), cx);
        }
    }

    /// 게임을 더하거나 고친다. `None`이면 지운다.
    pub fn set_game(&mut self, exe: &str, game: Option<Game>, cx: &mut Context<Self>) {
        match game {
            Some(game) => self.saved.games.insert(exe.to_owned(), game),
            None => self.saved.games.remove(exe),
        };
        watch_games(&self.watched, &self.saved);
        self.saved.save();
        self.follow_game(cx);
        cx.notify();
    }

    /// 소리 나는 버즈의 지금 음량. 게임 음량을 정할 때 여기서 시작한다.
    pub fn volume(&self) -> Option<u8> {
        let values = self.values(&self.main_buds()?.dongle.usb_id);
        values.get(&settings::VOLUME)?.get(1).copied()
    }

    pub fn history(&self, usb_id: &str) -> Option<&crate::history::History> {
        self.saved.dongles.get(usb_id).map(|known| &known.history)
    }

    pub fn set_low_alert(&mut self, percent: u8, cx: &mut Context<Self>) {
        self.saved.low_alert = percent;
        self.saved.save();
        self.alert_when_low();
        cx.notify();
    }

    /// 이어폰이 정한 퍼센트까지 줄면 한 번 알린다. 다시 넘게 차기 전에는 되풀이하지 않는다.
    fn alert_when_low(&mut self) {
        let limit = self.saved.low_alert;
        for one in &mut self.connected {
            let Some(levels) = one.now else { continue };
            if !newly_low(levels, limit, &mut one.low) {
                continue;
            }
            let low = ["왼쪽", "오른쪽"].into_iter().zip(levels.percent);
            let low = low.filter_map(|(part, p)| Some(format!("{part} {}%", p?)));
            let low: Vec<String> = low.collect();
            let row = self.rows.iter().find(|r| r.usb_id == one.dongle.usb_id);
            let _ = self.messages.try_send(Message::Notify {
                quiet: false,
                title: format!("{} 배터리 부족", full_name(row)),
                text: low.join(", "),
            });
        }
    }

    pub fn set_full_alert(&mut self, on: bool) {
        self.saved.full_alert = on;
        self.saved.save();
    }

    /// 케이스에 넣은 이어폰이 다 차는 순간에 한 번 알린다.
    fn alert_when_full(&mut self) {
        let now = unix_now();
        for one in &mut self.connected {
            let Some(known) = self.saved.dongles.get(&one.dongle.usb_id) else {
                continue;
            };
            let full = docked_full(one.link, one.now, known, now);
            if std::mem::replace(&mut one.full, full) == Some(false)
                && full == Some(true)
                && self.saved.full_alert
            {
                let row = self.rows.iter().find(|r| r.usb_id == one.dongle.usb_id);
                let reported = one.now.is_some_and(|l| l.charging[0] || l.charging[1]);
                let (what, text) = if reported {
                    ("충전 완료", "이어폰 배터리가 100%입니다.")
                } else {
                    (
                        "충전 완료 예상",
                        "충전 시간으로 셈한 값입니다. 꺼내면 실제 값이 표시됩니다.",
                    )
                };
                let _ = self.messages.try_send(Message::Notify {
                    quiet: false,
                    title: format!("{} {what}", full_name(row)),
                    text: text.into(),
                });
            }
        }
    }

    /// `source`의 설정을 나머지 모두에 맞추면 무엇이 바뀌는지
    pub fn plan(&self, source: &str) -> Plan {
        let nothing = Known::default();
        let known = |id: &str| self.saved.dongles.get(id).unwrap_or(&nothing);
        let from = &known(source).settings;
        let targets: Vec<&Row> = self.rows.iter().filter(|r| r.usb_id != source).collect();
        let differences: Vec<Values> = targets
            .iter()
            .map(|r| settings::difference(from, &known(&r.usb_id).settings))
            .collect();
        let lines = settings::LINES
            .iter()
            .map(|line| {
                let wanted = line.text(from);
                let cells = targets.iter().zip(&differences).map(|(row, difference)| {
                    let now = line.text(&known(&row.usb_id).settings);
                    let changes = difference.contains_key(&line.id) && wanted != now;
                    PlanCell { now, changes }
                });
                let targets: Vec<PlanCell> = cells.collect();
                PlanLine {
                    label: line.label,
                    source: wanted,
                    targets,
                }
            })
            .collect();
        let columns = self
            .rows
            .iter()
            .filter(|r| r.usb_id == source)
            .chain(targets.iter().copied())
            .map(|r| Column {
                usb_id: r.usb_id.clone(),
                name: r.name.clone(),
                linked: r.linked,
            })
            .collect();
        Plan { columns, lines }
    }

    /// 연결된 버즈는 바로 바꾸고, 꺼져 있는 버즈는 다음에 연결될 때 바꾼다. `skipped`는 건드리지 않는다.
    pub fn sync(&mut self, source: &str, skipped: &BTreeSet<String>, cx: &mut Context<Self>) {
        let from = self
            .saved
            .dongles
            .get(source)
            .map(|known| known.settings.clone())
            .unwrap_or_default();
        for one in &mut self.connected {
            if one.dongle.usb_id != source && skipped.contains(&one.dongle.usb_id) {
                continue;
            }
            let known = self
                .saved
                .dongles
                .entry(one.dongle.usb_id.clone())
                .or_default();
            known.pending.clear();
            one.sent.clear();
            one.refused.clear();
            if one.dongle.usb_id == source {
                continue;
            }
            known.pending = settings::difference(&from, &known.settings);
            if let Some(volume) = known.pending.remove(&WINDOWS_VOLUME)
                && let Some(endpoint) = &one.dongle.endpoint
                && audio::set_volume(endpoint, volume[0]).is_ok()
            {
                known.settings.insert(WINDOWS_VOLUME, volume);
            }
            one.apply(known);
        }
        self.saved.save();
        self.refresh(cx);
    }

    /// 기다리는 변경까지 넣은 설정. 고칠 때는 이 값을 보여 준다.
    pub fn values(&self, usb_id: &str) -> Values {
        let Some(known) = self.saved.dongles.get(usb_id) else {
            return Values::new();
        };
        let mut values = known.settings.clone();
        values.extend(known.pending.clone());
        values
    }

    /// 바꾸기로 했지만 아직 버즈에 쓰지 못한 설정이면, 버즈가 거절했는지를 준다.
    pub fn unwritten(&self, usb_id: &str, id: u8) -> Option<bool> {
        let known = self.saved.dongles.get(usb_id)?;
        known.pending.contains_key(&id).then(|| {
            let mut connected = self.connected.iter();
            connected.any(|c| c.dongle.usb_id == usb_id && c.refused.contains(&id))
        })
    }

    /// 설정 하나를 바꾼다. 꺼져 있는 버즈는 다음에 연결될 때 바뀐다.
    pub fn change(&mut self, usb_id: &str, id: u8, value: Vec<u8>, cx: &mut Context<Self>) {
        let mut connected = self.connected.iter_mut();
        let Some(one) = connected.find(|c| c.dongle.usb_id == usb_id) else {
            return;
        };
        let known = self.saved.dongles.entry(usb_id.to_owned()).or_default();
        if rehearsing() {
            eprintln!("바꾸는 척: {id:#04x} {value:?}");
            known.settings.insert(id, value);
        } else if id == WINDOWS_VOLUME {
            if let Some(endpoint) = &one.dongle.endpoint
                && audio::set_volume(endpoint, value[0]).is_ok()
            {
                known.settings.insert(id, value);
            }
        } else {
            one.change(known, id, value);
        }
        self.unsaved = true;
        self.refresh(cx);
        // 줄 내용은 그대로여도 고치는 화면은 새 값을 보여야 한다
        cx.notify();
    }

    /// 새 키를 기다린다. 그동안은 정해 둔 단축키를 다시 누를 수 있게 모두 멈춘다.
    pub fn record(&mut self, action: Option<Action>, cx: &mut Context<Self>) {
        match action {
            Some(_) => self.shortcuts.stop(),
            None if self.recording.is_none() => return,
            None => self.shortcuts.start(&self.saved.shortcuts),
        }
        self.recording = action.map(|action| (action, None));
        cx.notify();
    }

    /// 기다리던 키가 눌렸다. 쓸 수 없는 키면 이유를 보이고 계속 기다린다.
    pub fn recorded(&mut self, pressed: &Keystroke, cx: &mut Context<Self>) {
        let Some((action, _)) = self.recording else {
            return;
        };
        let key = shortcuts::from_keystroke(pressed).map_err(str::to_owned);
        let checked = key.and_then(|key| {
            let text = key.into_string();
            let mut others = self.saved.shortcuts.iter();
            if let Some((other, _)) = others.find(|o| *o.0 != action.key() && *o.1 == text) {
                let other = Action::from_key(other).map_or("다른 단축키", Action::label);
                return Err(format!("‘{other}’에 쓰고 있는 키입니다"));
            }
            if !self.shortcuts.can_use(key) {
                return Err("Windows나 다른 프로그램이 쓰는 키입니다".into());
            }
            Ok(text)
        });
        match checked {
            Ok(text) => {
                self.saved.shortcuts.insert(action.key().into(), text);
                self.saved.save();
                self.record(None, cx);
            }
            Err(why) => {
                self.recording = Some((action, Some(why)));
                cx.notify();
            }
        }
    }

    pub fn forget_shortcut(&mut self, action: Action, cx: &mut Context<Self>) {
        self.saved.shortcuts.remove(action.key());
        self.saved.save();
        self.recording = None;
        self.shortcuts.start(&self.saved.shortcuts);
        cx.notify();
    }

    pub fn shortcut(&mut self, id: u32, cx: &mut Context<Self>) {
        let Some(action) = self.shortcuts.action(id) else {
            return;
        };
        let done = self.act(action, None, cx);
        self.say_done(Alert::Shortcut, action, done, cx);
    }

    /// 단축키와 Stream Deck이 가리키는 버즈: 소리가 나가는 버즈, 아니면 연결된 첫 버즈
    fn main_buds(&self) -> Option<&Connected> {
        let output = audio::default_output();
        let mut linked = self.connected.iter().filter(|c| c.linked());
        let first = linked.clone().next();
        linked
            .find(|c| output.is_some() && c.dongle.endpoint == output)
            .or(first)
    }

    /// 단축키나 Stream Deck으로 한 일. 창을 여닫는 것은 바로 보이므로 알리지 않는다.
    fn say_done(
        &mut self,
        alert: Alert,
        action: Action,
        done: Result<Option<(String, String)>, &'static str>,
        cx: &mut Context<Self>,
    ) {
        match done {
            Ok(None) => {}
            Ok(Some((name, text))) => self.say(alert, name, text, cx),
            Err(why) => self.say(alert, action.label().into(), why.into(), cx),
        }
    }

    /// 단축키나 Stream Deck 단추 하나. 알릴 버즈 이름과 한 일을 돌려준다. 꺼져 있는 버즈는 건드리지 않는다.
    fn act(
        &mut self,
        action: Action,
        usb_id: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<Option<(String, String)>, &'static str> {
        const OFF: &str = "연결된 버즈가 없습니다";
        const UNREAD: &str = "버즈의 설정을 아직 읽지 못했습니다";
        if action == Action::Window {
            self.toggle(cx);
            return Ok(None);
        }
        let chosen = match usb_id {
            Some(id) => {
                let mut linked = self.connected.iter().filter(|c| c.linked());
                linked.find(|c| c.dongle.usb_id == id)
            }
            None if action == Action::Output => self.next_output(),
            None => self.main_buds(),
        };
        let one = chosen.ok_or(OFF)?;
        let id = one.dongle.usb_id.clone();
        let name = self.name_of(&id);
        let values = self.values(&id);
        let (item, value) = match action {
            Action::Window => return Ok(None),
            Action::Output => {
                let endpoint = one.dongle.endpoint.as_deref();
                let endpoint = endpoint.ok_or("이 버즈의 소리 장치가 꺼져 있습니다")?;
                if !rehearsing() {
                    audio::switch_to(endpoint, &self.outputs())
                        .map_err(|_| "소리 출력을 바꾸지 못했습니다")?;
                }
                self.refresh(cx);
                return Ok(Some((name, "이제 여기서 소리가 나옵니다".into())));
            }
            Action::Noise => (settings::NOISE, settings::next_noise(&values)),
            Action::Mic => (settings::MIC, settings::flipped_mic(&values)),
            Action::VolumeUp => (settings::VOLUME, settings::louder(&values, VOLUME_STEP)),
            Action::VolumeDown => (settings::VOLUME, settings::louder(&values, -VOLUME_STEP)),
        };
        let value = value.ok_or(UNREAD)?;
        let text = settings::told(item, &value);
        if values.get(&item) != Some(&value) {
            self.change(&id, item, value, cx);
        }
        Ok(text.map(|text| (name, text)))
    }

    /// 연결된 버즈 가운데 지금 소리가 나가는 버즈의 다음 것
    fn next_output(&self) -> Option<&Connected> {
        let output = audio::default_output();
        let linked: Vec<&Connected> = self.connected.iter().filter(|c| c.linked()).collect();
        let playing = |c: &&Connected| output.is_some() && c.dongle.endpoint == output;
        let next = linked.iter().position(playing).map_or(0, |at| at + 1);
        linked.get(next % linked.len().max(1)).copied()
    }

    pub fn deck(&mut self, request: &deck::Request, cx: &mut Context<Self>) -> deck::State {
        let first = !self.deck_linked();
        self.deck_seen = Some(Instant::now());
        if first {
            cx.notify();
        }
        let error = request.action.as_deref().and_then(|action| {
            let Some(action) = Action::from_key(action) else {
                return Some("이 버전에 없는 기능입니다");
            };
            let done = self.act(action, request.buds.as_deref(), cx);
            let error = done.as_ref().err().copied();
            self.say_done(Alert::Deck, action, done, cx);
            error
        });
        let output = audio::default_output();
        let main = self.main_buds().map(|c| c.dongle.usb_id.clone());
        let buds = self.connected.iter().zip(&self.rows).map(|(one, row)| {
            let values = self.values(&row.usb_id);
            let first = |id: u8, at: usize| values.get(&id).and_then(|v| v.get(at).copied());
            let known = row.color.id != Color::UNKNOWN;
            let colors = row.color.shades.iter().filter(|_| known);
            deck::Buds {
                id: row.usb_id.clone(),
                name: row.name.clone(),
                colors: colors.map(|c| format!("#{c:06X}")).collect(),
                status: row.status.clone(),
                linked: row.linked,
                playing: output.is_some() && one.dongle.endpoint == output,
                main: main.as_ref() == Some(&row.usb_id),
                parts: row
                    .buds
                    .iter()
                    .chain([&row.case])
                    .map(|cell| deck::Part {
                        percent: cell.percent,
                        live: cell.live,
                        estimated: cell.estimated,
                        charging: cell.charging,
                    })
                    .collect(),
                noise: first(settings::NOISE, 0),
                muted: first(settings::MIC, 0).map(|v| v == 1),
                volume: first(settings::VOLUME, 1),
            }
        });
        deck::State {
            version: update::VERSION,
            error,
            buds: buds.collect(),
        }
    }

    /// 플러그인은 1초마다 물어본다
    pub fn deck_linked(&self) -> bool {
        self.deck_seen
            .is_some_and(|at| at.elapsed() < Duration::from_secs(5))
    }

    /// `None`이면 이어폰이 알려 준 색으로 되돌린다.
    pub fn recolor(&mut self, usb_id: &str, color: Option<u8>, cx: &mut Context<Self>) {
        let known = self.saved.dongles.entry(usb_id.to_owned()).or_default();
        known.chosen_color = color;
        self.saved.save();
        self.refresh(cx);
    }

    /// 아직 쓰지 않은 동기화를 그만둔다.
    pub fn cancel_sync(&mut self, cx: &mut Context<Self>) {
        for known in self.saved.dongles.values_mut() {
            known.pending.clear();
        }
        self.saved.save();
        self.refresh(cx);
    }

    pub fn set_auto_switch(&mut self, on: bool) {
        self.saved.auto_switch = on;
        self.saved.save();
    }

    /// Windows 소리 장치 이름까지 바꾼다. 비우면 제품 이름으로 돌아간다.
    pub fn rename(&mut self, usb_id: &str, name: &str, cx: &mut Context<Self>) {
        let name: String = name.trim().chars().take(40).collect();
        let known = self.saved.dongles.entry(usb_id.to_owned()).or_default();
        known.name = Some(name);
        self.saved.save();
        self.refresh(cx);
    }

    pub fn moved(&mut self, to: Point<Pixels>) {
        let to = Some((to.x.into(), to.y.into()));
        self.unsaved |= self.saved.position != to;
        self.saved.position = to;
    }
}

/// 알림을 모으는 시간
const SETTLE: Duration = Duration::from_millis(400);

/// 단축키 한 번에 바뀌는 버즈 음량(30칸 중)
const VOLUME_STEP: i8 = 2;

/// 시험할 때 실제 버즈와 Windows 설정을 바꾸지 않는다. 배포 빌드에는 없다.
fn rehearsing() -> bool {
    cfg!(debug_assertions) && std::env::var_os("INZONE_REHEARSE").is_some()
}

impl Connected {
    fn linked(&self) -> bool {
        self.link.is_some_and(Link::any)
    }

    /// 사용자가 고른 값. 앞서 보낸 값의 답이 오기 전에 되돌려도 빠지지 않게, 읽어 둔 값과 견주지 않고 보낸다.
    fn change(&mut self, known: &mut Known, id: u8, value: Vec<u8>) {
        if !settings::writable(id, &value) {
            return;
        }
        known.pending.insert(id, value.clone());
        self.refused.remove(&id);
        // 아직 이 항목을 읽지 못했으면 읽은 뒤에 `apply`가 보낸다
        if self.fresh.contains(&id) {
            self.sent.insert(id);
            let _ = self.changes.send(Values::from([(id, value)]));
        } else {
            self.sent.remove(&id);
        }
    }

    /// 기다리던 설정 가운데 이번 연결에서 지금 값을 읽은 것만 견주어, 다르면 바꾸고 같으면 지운다.
    fn apply(&mut self, known: &mut Known) {
        let left = settings::remaining(&known.pending, &known.settings);
        let fresh = &self.fresh;
        known
            .pending
            .retain(|id, _| !fresh.contains(id) || left.contains_key(id));
        let ready: Values = left
            .into_iter()
            .filter(|(id, _)| self.fresh.contains(id) && self.sent.insert(*id))
            .collect();
        if !ready.is_empty() {
            let _ = self.changes.send(ready);
        }
    }
}

/// 새로 읽지 못한 칸은 전에 알던 값을 둔다.
fn keep(known: &mut [Option<String>; 3], new: [Option<String>; 3]) {
    for (old, new) in known.iter_mut().zip(new) {
        if new.is_some() {
            *old = new;
        }
    }
}

/// 이어폰이 무선으로 답하지 않는 쪽
fn away(link: Option<Link>) -> [bool; 2] {
    [
        link.is_some_and(|l| !l.left),
        link.is_some_and(|l| !l.right),
    ]
}

/// 알림에 쓰는 이름. 이름에 색이 없으면 붙인다.
fn full_name(row: Option<&Row>) -> String {
    let Some(row) = row else {
        return "INZONE Buds".into();
    };
    if row.name.contains(row.color.name) {
        row.name.clone()
    } else {
        format!("{} {}", row.name, row.color.name)
    }
}

fn watch_games(watched: &Watched, saved: &Saved) {
    let names = saved.games.keys().cloned().collect();
    *watched.lock().unwrap_or_else(PoisonError::into_inner) = names;
}

/// 어느 한쪽이 방금 부족해졌는지. 다른 쪽을 이미 알렸으면 또 알리지 않는다.
fn newly_low(levels: Levels, limit: u8, told: &mut [bool; 2]) -> bool {
    let before = *told;
    for (i, told) in told.iter_mut().enumerate() {
        // 답하지 않는 쪽은 알린 적이 있는지만 그대로 기억한다
        if let Some(percent) = levels.percent[i] {
            *told = limit > 0 && !levels.charging[i] && percent <= limit;
        }
    }
    before == [false; 2] && *told != before
}

/// 케이스에 있는(충전 중이거나 꺼진) 이어폰이 모두 찼는지
fn docked_full(link: Option<Link>, now: Option<Levels>, known: &Known, at: i64) -> Option<bool> {
    let levels = now.unwrap_or_default();
    let away = away(link);
    let docked = [0, 1].into_iter().filter_map(|i| {
        if levels.charging[i] {
            levels.percent[i]
        } else if away[i] {
            Some(known.drains[i].estimate(known.last[i]?, at))
        } else {
            None
        }
    });
    docked.min().map(|lowest| lowest == 100)
}

fn remember(known: &mut Known, levels: Levels) {
    let at = unix_now();
    for (i, percent) in levels.percent.into_iter().enumerate() {
        let Some(percent) = percent else { continue };
        let now = Reading { percent, at };
        let last = known.last[i].replace(now);
        // 케이스는 소모를 재지 않는다
        if let Some(drain) = known.drains.get_mut(i) {
            drain.add(last, now);
            if !levels.charging[i] {
                let day = local(at);
                let date = u32::from(day.wYear) * 10_000
                    + u32::from(day.wMonth) * 100
                    + u32::from(day.wDay);
                known.history.add(date, i, last, now);
            }
        }
    }
}

/// 제품 이름. 여러 대면 모델 색을, 색까지 같거나 모르면 번호를 붙인다.
fn original_names(colors: &[Color]) -> Vec<String> {
    let name = |(i, color): (usize, &Color)| {
        let mut name = String::from("INZONE Buds");
        if colors.len() == 1 {
            return name;
        }
        if color.id != Color::UNKNOWN {
            name = format!("{name} {}", color.name);
        }
        let like = |all: &[Color]| all.iter().filter(|c| c.id == color.id).count();
        if like(colors) > 1 {
            name = format!("{name} {}", like(&colors[..i]) + 1);
        }
        name
    };
    colors.iter().enumerate().map(name).collect()
}

fn row(one: &Connected, known: &Known, original: String, playing: bool) -> Row {
    let seen = known.last.iter().flatten().map(|r| r.at).max();
    let mut status = match (one.checked, one.now) {
        (false, _) => "확인 중".into(),
        (true, Some(_)) if playing => "소리 출력 중".into(),
        (true, Some(_)) => "연결됨".into(),
        (true, None) => "연결 안 됨".into(),
    };
    let now = one.now.unwrap_or_default();
    if !known.pending.is_empty() {
        status = if !one.link.is_some_and(Link::any) {
            "연결되면 설정 바뀜".into()
        } else if one.refused.is_empty() {
            "설정 바꾸는 중".into()
        } else {
            "설정 일부를 바꾸지 못함".into()
        };
    }
    let away = away(one.link);
    let at = unix_now();
    let [left, right, case] = [0, 1, 2].map(|i| {
        let (live, charging) = (now.percent[i].is_some(), now.charging[i]);
        let last = known.last[i];
        // 케이스에 넣은 것과 전원이 꺼진 것은 구분되지 않는다
        let guess = (i < 2 && away[i] && !live)
            .then(|| last.map(|last| known.drains[i].estimate(last, at)))
            .flatten();
        let note = if charging {
            "충전 중".into()
        } else if !one.checked && !live {
            "확인 중".into()
        } else if guess.is_some() {
            "충전 예상".into()
        } else if i < 2 && away[i] {
            "꺼짐".into()
        } else if i < 2 && live {
            let rate = known.drains[i].per_hour().filter(|rate| *rate > 0.0);
            match (rate, now.percent[i]) {
                (Some(rate), Some(left)) => format!("{} 남음", hours(f64::from(left) / rate)),
                _ => "소모 측정 중".into(),
            }
        } else {
            String::new()
        };
        Cell {
            part: ["왼쪽", "오른쪽", "케이스"][i],
            percent: now.percent[i].or(guess).or(last.map(|r| r.percent)),
            estimated: guess.is_some(),
            live,
            charging,
            note,
        }
    });
    Row {
        usb_id: one.dongle.usb_id.clone(),
        name: match &known.name {
            Some(name) if !name.is_empty() => Some(name.clone()),
            None => one.dongle.sound_name.clone(),
            Some(_) => None,
        }
        .unwrap_or_else(|| original.clone()),
        original,
        color: color(known.chosen_color.or(known.color)),
        color_chosen: known.chosen_color.is_some(),
        status,
        buds: [left, right],
        case,
        details: details(one, known, now, seen),
        linked: one.link.is_some_and(Link::any),
        waiting: !one.checked,
        pending: known.pending.len(),
    }
}

/// 설정이 아닌 나머지 정보 전부. 읽지 못한 줄은 뺀다.
fn details(
    one: &Connected,
    known: &Known,
    now: Levels,
    seen: Option<i64>,
) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    for (i, label) in ["왼쪽 배터리", "오른쪽 배터리"].into_iter().enumerate() {
        let drain = &known.drains[i];
        let mut facts = Vec::new();
        if let (None, Some(last)) = (now.percent[i], known.last[i]) {
            facts.push(format!("마지막 {}% ({})", last.percent, clock(last.at)));
        }
        if let Some(rate) = drain.per_hour() {
            facts.push(format!("시간당 {rate:.1}% 소모"));
        }
        if let Some(charge) = drain.charged {
            let minutes = charge.seconds / 60;
            facts.push(format!("{minutes}분 동안 {}% 충전", charge.gained));
        }
        if facts.is_empty() {
            facts.push("소모 측정 중".into());
        }
        found.push((label, facts.join(", ")));
    }
    let link = match one.link {
        Some(link) => match (link.left, link.right) {
            (true, true) => "양쪽",
            (true, false) => "왼쪽만",
            (false, true) => "오른쪽만",
            (false, false) => "없음",
        },
        None => "확인 중",
    };
    found.push(("연결된 이어폰", link.into()));
    if let Some(route) = known.settings.get(&settings::DESTINATION) {
        let route = if route == &[0] {
            "USB 동글"
        } else {
            "블루투스"
        };
        found.push(("연결 방식", route.into()));
    }
    if let Some(seen) = seen {
        found.push(("마지막 확인", clock(seen)));
    }
    if settings::volume_muted(&known.settings) {
        found.push(("버즈 소리", "음소거".into()));
    }
    let speaker = match (&one.dongle.sound_name, &one.dongle.endpoint) {
        (_, Some(_)) => "켜짐",
        (Some(_), None) => "꺼 둠",
        (None, None) => "없음",
    };
    found.push(("Windows 소리 장치", speaker.into()));
    if let Some(color) = known.color {
        let name = COLORS.iter().find(|c| c.id == color).map(|c| c.name);
        let name = name.map_or_else(|| format!("모르는 색 ({color})"), str::to_owned);
        found.push(("이어폰이 알려 준 색", name));
    }
    found.extend(versions(&known.firmware).map(|v| ("펌웨어", v)));
    found.extend(parts(&known.serials).map(|v| ("일련번호", v)));
    found.push(("모델", "INZONE Buds (WF-G700N)".into()));
    found
}

/// 셋이 같으면 하나만 적는다.
fn versions(all: &[Option<String>; 3]) -> Option<String> {
    match all {
        [Some(left), Some(right), Some(dongle)] if left == right && right == dongle => {
            Some(left.clone())
        }
        _ => parts(all),
    }
}

fn parts(all: &[Option<String>; 3]) -> Option<String> {
    let named = ["왼쪽", "오른쪽", "동글"].into_iter().zip(all);
    let found: Vec<String> = named
        .filter_map(|(part, text)| Some(format!("{part} {}", text.as_ref()?)))
        .collect();
    (!found.is_empty()).then(|| found.join(", "))
}

fn hours(hours: f64) -> String {
    if hours < 1.0 {
        format!("{:.0}분", hours * 60.0)
    } else {
        format!("{hours:.0}시간")
    }
}

/// 버즈 그림의 밝은 곳, 몸체, 어두운 곳 색
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub id: u8,
    pub name: &'static str,
    pub shades: [u32; 3],
}

impl Color {
    /// 색을 못 읽었거나 모르는 번호. 선으로만 그린다.
    pub const UNKNOWN: u8 = 0;
}

/// 앞의 넷은 소니 헤드폰이 공통으로 쓰는 색 번호다(INZONE Hub도 12를 주황으로 다룬다).
/// 200번대는 직접 고르는 색으로 여기서 붙인 번호다.
pub const COLORS: [Color; 8] = [
    color_of(2, "화이트", [0xFFFFFF, 0xECEEF1, 0xC3C7CE]),
    color_of(1, "블랙", [0x5A5C62, 0x2B2C30, 0x131416]),
    color_of(14, "퍼플", [0xB79BF2, 0x7D56CF, 0x4A2C93]),
    color_of(12, "오렌지", [0xFFB27A, 0xFF6A13, 0xB74200]),
    color_of(200, "레드", [0xF49A9A, 0xD93A3A, 0x8E1717]),
    color_of(201, "핑크", [0xFFD0E0, 0xF08DB2, 0xB6557C]),
    color_of(202, "블루", [0x9CC4FF, 0x3F7FE0, 0x1C4796]),
    color_of(203, "그린", [0xA6E3BE, 0x3FA870, 0x1C6240]),
];

const fn color_of(id: u8, name: &'static str, shades: [u32; 3]) -> Color {
    Color { id, name, shades }
}

fn color(id: Option<u8>) -> Color {
    let known = COLORS.into_iter().find(|c| Some(c.id) == id);
    known.unwrap_or(color_of(Color::UNKNOWN, "", [0xFFFFFF; 3]))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// 오늘이면 "20:05", 아니면 "12월 24일 20:05"
fn clock(at: i64) -> String {
    let (then, today) = (local(at), local(unix_now()));
    let time = format!("{:02}:{:02}", then.wHour, then.wMinute);
    if (then.wYear, then.wMonth, then.wDay) == (today.wYear, today.wMonth, today.wDay) {
        time
    } else {
        format!("{}월 {}일 {time}", then.wMonth, then.wDay)
    }
}

fn local(at: i64) -> SYSTEMTIME {
    // 1601년부터 100나노초 단위로 센 값
    let ticks = u64::try_from((at + 11_644_473_600).saturating_mul(10_000_000)).unwrap_or(0);
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: 모든 포인터는 이 함수의 지역 변수를 가리킨다.
    unsafe {
        let _ = FileTimeToSystemTime(&file, &mut utc);
        let _ = SystemTimeToTzSpecificLocalTime(None, &utc, &mut local);
    }
    local
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn one(link: (bool, bool), now: Option<Levels>) -> Connected {
        let dongle = Dongle {
            hid_path: String::new(),
            usb_id: "a".into(),
            sound_name: None,
            endpoint: None,
        };
        let link = Some(Link {
            left: link.0,
            right: link.1,
        });
        Connected {
            session: 1,
            dongle,
            link,
            now,
            checked: true,
            changes: mpsc::channel().0,
            fresh: BTreeSet::new(),
            sent: BTreeSet::new(),
            refused: BTreeSet::new(),
            full: None,
            low: [false; 2],
        }
    }

    #[test]
    fn warns_about_low_buds_once() {
        let levels = |left, right, charging| Levels {
            percent: [left, right, Some(5)],
            charging: [charging, false, false],
        };
        let mut told = [false; 2];
        let mut low =
            |left, right, charging| newly_low(levels(left, right, charging), 20, &mut told);
        assert!(!low(Some(21), Some(30), false));
        assert!(low(Some(20), Some(30), false));
        assert!(!low(Some(19), Some(29), false));
        // 오른쪽까지 줄거나 잠깐 끊겨도 되풀이하지 않는다
        assert!(!low(Some(18), Some(20), false));
        assert!(!low(None, None, false));
        assert!(!low(Some(17), Some(20), false));
        // 충전한 뒤에는 다시 알린다
        assert!(!low(Some(18), Some(60), true));
        assert!(low(Some(20), Some(50), false));
        assert!(!newly_low(
            levels(Some(0), Some(1), false),
            0,
            &mut [false; 2]
        ));
    }

    #[test]
    fn a_quick_second_press_is_sent_too() {
        let (sender, sent) = mpsc::channel();
        let mut one = one((true, true), None);
        one.changes = sender;
        let (off, on) = (vec![0, 255, 255], vec![1, 255, 255]);
        let mut known = Known::default();
        // 읽기 전에는 보내지 않고, 읽은 뒤 다르면 보낸다
        one.change(&mut known, settings::MIC, off.clone());
        assert!(sent.try_recv().is_err());
        known.settings.insert(settings::MIC, on.clone());
        one.fresh.insert(settings::MIC);
        one.apply(&mut known);
        // 버즈가 답하기 전에 되돌린다
        one.change(&mut known, settings::MIC, on.clone());
        let values: Vec<Values> = sent.try_iter().collect();
        assert_eq!(values.len(), 2);
        assert_eq!(values[0][&settings::MIC], off);
        assert_eq!(values[1][&settings::MIC], on);
        // 마지막 답까지 오면 더 보낼 것이 없다
        for reply in [off, on] {
            known.settings.insert(settings::MIC, reply);
            one.apply(&mut known);
        }
        assert!(known.pending.is_empty() && sent.try_recv().is_err());
    }

    #[test]
    fn keeps_last_value_of_a_docked_bud() {
        let mut known = Known::default();
        remember(
            &mut known,
            Levels {
                percent: [Some(80), Some(70), Some(95)],
                ..Default::default()
            },
        );
        let now = Levels {
            percent: [Some(79), None, Some(95)],
            ..Default::default()
        };
        remember(&mut known, now);
        let row = row(
            &one((true, false), Some(now)),
            &known,
            "버즈 1".into(),
            true,
        );
        assert_eq!(row.status, "소리 출력 중");
        assert_eq!((row.buds[0].percent, row.buds[0].live), (Some(79), true));
        assert_eq!((row.buds[1].percent, row.buds[1].live), (Some(70), false));
        assert!(row.buds[1].estimated && !row.buds[0].estimated);
        assert_eq!(row.buds[1].note, "충전 예상");
    }

    #[test]
    fn shows_reported_charging() {
        let now = Levels {
            percent: [Some(50); 3],
            charging: [true, false, true],
        };
        let row = row(
            &one((true, true), Some(now)),
            &Known::default(),
            "버즈 1".into(),
            false,
        );
        assert!(row.case.charging);
        assert_eq!(row.buds.map(|c| c.note), ["충전 중", "소모 측정 중"]);
    }

    #[test]
    fn applies_waiting_settings_once_after_reading() {
        let (changes, sent) = mpsc::channel();
        let mut buds = one((true, true), None);
        buds.changes = changes;
        let mut known = Known {
            pending: Values::from([(0x84, vec![1]), (0x83, vec![0]), (0x22, vec![50])]),
            ..Default::default()
        };
        // 이번 연결에서 읽기 전에는 보내지 않는다
        buds.apply(&mut known);
        assert!(sent.try_recv().is_err());
        // 이미 같은 것은 지우고 다른 것만 한 번 보낸다
        known.settings = Values::from([(0x84, vec![0]), (0x83, vec![0])]);
        buds.fresh.extend([0x84, 0x83]);
        buds.apply(&mut known);
        buds.apply(&mut known);
        assert_eq!(
            sent.try_iter().collect::<Vec<_>>(),
            [Values::from([(0x84, vec![1])])]
        );
        assert_eq!(
            known.pending.keys().copied().collect::<Vec<_>>(),
            [0x22, 0x84]
        );
        // 바뀐 것을 확인하면 끝난다
        known.settings.insert(0x84, vec![1]);
        buds.apply(&mut known);
        assert_eq!(known.pending.keys().copied().collect::<Vec<_>>(), [0x22]);
    }

    #[test]
    fn knows_when_docked_buds_are_full() {
        let link = |left, right| Some(Link { left, right });
        let mut known = Known::default();
        assert_eq!(docked_full(link(false, false), None, &known, 0), None);
        known.last = [90, 80, 50].map(|percent| Some(Reading { percent, at: 0 }));
        // 분당 0.83%: 왼쪽은 12분, 오른쪽은 24분
        assert_eq!(
            docked_full(link(false, false), None, &known, 15 * 60),
            Some(false)
        );
        assert_eq!(
            docked_full(link(false, true), None, &known, 15 * 60),
            Some(true)
        );
        assert_eq!(
            docked_full(link(false, false), None, &known, 25 * 60),
            Some(true)
        );
        assert_eq!(docked_full(link(true, true), None, &known, 25 * 60), None);
        let live = Levels {
            percent: [Some(100), Some(99), None],
            charging: [true, true, false],
        };
        assert_eq!(
            docked_full(link(true, true), Some(live), &known, 0),
            Some(false)
        );
    }

    #[test]
    fn original_names_tell_buds_apart() {
        let (purple, white) = (COLORS[2], COLORS[0]);
        let color_of = |c: Color| format!("INZONE Buds {}", c.name);
        assert_eq!(original_names(&[purple]), ["INZONE Buds"]);
        assert_eq!(
            original_names(&[purple, white]),
            [color_of(purple), color_of(white)]
        );
        assert_eq!(
            original_names(&[color(None), purple, color(None)]),
            ["INZONE Buds 1", &color_of(purple), "INZONE Buds 2"]
        );
    }
}
