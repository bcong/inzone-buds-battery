//! 실행 파일 옆 settings.json에 남기는 설정과 마지막 값

use crate::drain::{Drain, Reading};
use crate::settings::Values;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// 동글 하나에서 마지막으로 알아낸 것. 이어폰이 꺼져 있을 때 흐리게 보여 준다.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    pub last: [Option<Reading>; 3],
    pub drains: [Drain; 2],
    pub color: Option<u8>,
    /// 사용자가 직접 고른 색. 없으면 이어폰이 알려 준 색을 쓴다.
    pub chosen_color: Option<u8>,
    /// 왼쪽, 오른쪽, 동글의 일련번호와 펌웨어 버전
    pub serials: [Option<String>; 3],
    pub firmware: [Option<String>; 3],
    /// 마지막으로 읽은 설정
    pub settings: Values,
    /// 다음에 연결되면 써 넣을 설정
    pub pending: Values,
    /// Windows 소리 장치에 아직 넣지 못한 이름. 비어 있으면 제품 이름을 뜻한다.
    /// 넣고 나면 지우고 Windows 이름을 그대로 쓴다.
    pub name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub position: Option<(f32, f32)>,
    pub auto_switch: bool,
    pub on_top: bool,
    pub full_alert: bool,
    /// 이름이 Windows와 동기화된다는 안내를 확인했는지. 그 전에는 Windows 이름을 바꾸지 않는다.
    pub names_told: bool,
    pub auto_update: bool,
    /// 마지막으로 바꿔 넣은 버전. 바꿨는데도 옛 버전이면 스스로 되풀이하지 않는다.
    pub installed: Option<String>,
    /// 하는 일과 키. 처음에는 비어 있다. 모르는 이름이 있어도 나머지는 읽히게 글자로 둔다.
    pub shortcuts: BTreeMap<String, String>,
    pub dongles: BTreeMap<String, Known>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            position: None,
            auto_switch: true,
            on_top: true,
            full_alert: true,
            names_told: false,
            auto_update: true,
            installed: None,
            shortcuts: BTreeMap::new(),
            dongles: BTreeMap::new(),
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(
        std::env::current_exe()
            .ok()?
            .with_file_name("settings.json"),
    )
}

impl Saved {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    /// 쓰지 못해도 배터리 표시에는 영향이 없어 넘어간다.
    pub fn save(&self) {
        if let (Some(path), Ok(json)) = (path(), serde_json::to_vec(self)) {
            let _ = std::fs::write(path, json);
        }
    }
}
