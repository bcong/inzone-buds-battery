//! 실행 파일 옆 settings.json에 남기는 설정과 마지막 값

use crate::drain::{Drain, Reading};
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
    /// 사용자가 직접 붙인 이름. 없으면 Windows 소리 장치 이름을 쓴다.
    pub name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub position: Option<(f32, f32)>,
    pub auto_switch: bool,
    pub on_top: bool,
    pub dongles: BTreeMap<String, Known>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            position: None,
            auto_switch: true,
            on_top: true,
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
