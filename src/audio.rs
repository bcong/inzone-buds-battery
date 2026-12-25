//! Windows 기본 출력 장치를 읽고 바꾼다.

use anyhow::Result;
use std::collections::BTreeMap;
use std::ffi::c_void;
use windows::Win32::Media::Audio::{
    ERole, IMMDeviceEnumerator, MMDeviceEnumerator, eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows_core::{GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR, interface};

const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

// 문서화되지 않았지만 소리 장치 전환 프로그램들이 공통으로 쓰는 Windows 인터페이스.
// 앞의 열 개는 부르지 않고 순서만 맞춘다.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn unused1(&self) -> HRESULT;
    fn unused2(&self) -> HRESULT;
    fn unused3(&self) -> HRESULT;
    fn unused4(&self) -> HRESULT;
    fn unused5(&self) -> HRESULT;
    fn unused6(&self) -> HRESULT;
    fn unused7(&self) -> HRESULT;
    fn unused8(&self) -> HRESULT;
    fn unused9(&self) -> HRESULT;
    fn unused10(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

pub fn default_output() -> Option<String> {
    output_for(eConsole)
}

fn output_for(role: ERole) -> Option<String> {
    // SAFETY: GPUI가 주 스레드의 COM을 초기화해 두었고 이 모듈은 주 스레드에서만 부른다.
    // GetId가 준 문자열은 복사한 뒤 한 번만 해제한다.
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let id = devices
            .GetDefaultAudioEndpoint(eRender, role)
            .ok()?
            .GetId()
            .ok()?;
        let text = id.to_string().ok();
        CoTaskMemFree(Some(id.0 as *const c_void));
        text
    }
}

/// 통신용 출력을 버즈가 아닌 장치로 따로 정해 두었으면 그 설정은 건드리지 않는다.
pub fn switch_to(endpoint: &str, buds: &BTreeMap<String, bool>) -> Result<()> {
    let call = output_for(eCommunications);
    let follow_call = call == default_output() || call.is_some_and(|id| buds.contains_key(&id));
    let id = HSTRING::from(endpoint);
    // SAFETY: 인터페이스 정의는 위의 순서와 같고 id는 호출이 끝날 때까지 살아 있다.
    unsafe {
        let config: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        config
            .set_default_endpoint(PCWSTR(id.as_ptr()), eConsole)
            .ok()?;
        config
            .set_default_endpoint(PCWSTR(id.as_ptr()), eMultimedia)
            .ok()?;
        if follow_call {
            config
                .set_default_endpoint(PCWSTR(id.as_ptr()), eCommunications)
                .ok()?;
        }
    }
    Ok(())
}

/// 어느 버즈로 소리를 돌릴지 정한다. 새로 연결된 쪽이 우선이고 `None`이면 그대로 둔다.
/// `before`는 직전 연결 여부(처음이면 `None`), `buds`는 출력 장치 ID별 지금 연결 여부.
pub fn target(
    changed: &str,
    before: Option<bool>,
    now: bool,
    buds: &BTreeMap<String, bool>,
    current: Option<&str>,
) -> Option<String> {
    if now && before == Some(false) {
        return (current != Some(changed)).then(|| changed.to_owned());
    }
    // 쓰던 버즈가 꺼졌거나 프로그램을 막 켰을 때: 기본 출력이 꺼진 버즈면 켜져 있는 버즈로
    if buds.get(current?) != Some(&false) {
        return None;
    }
    buds.iter()
        .find(|(_, linked)| **linked)
        .map(|(id, _)| id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(
        changed: &str,
        before: Option<bool>,
        now: bool,
        one: bool,
        two: bool,
        current: &str,
    ) -> Option<String> {
        let buds = BTreeMap::from([("1".to_owned(), one), ("2".to_owned(), two)]);
        target(changed, before, now, &buds, Some(current))
    }

    #[test]
    fn follows_the_buds() {
        let two = Some("2".to_owned());
        // 2를 새로 연결하면 1이 켜져 있거나 스피커를 쓰던 중이어도 2로
        assert_eq!(pick("2", Some(false), true, true, true, "1"), two);
        assert_eq!(pick("2", Some(false), true, false, true, "speaker"), two);
        // 쓰던 1이 꺼지면 켜져 있는 2로
        assert_eq!(pick("1", Some(true), false, false, true, "1"), two);
        // 막 켰을 때 기본 출력이 꺼진 1이면 2로
        assert_eq!(pick("2", None, true, false, true, "1"), two);
    }

    #[test]
    fn otherwise_leaves_sound_alone() {
        assert_eq!(pick("2", Some(false), true, true, true, "2"), None);
        assert_eq!(pick("1", Some(true), false, false, false, "1"), None);
        assert_eq!(pick("1", Some(true), false, false, true, "speaker"), None);
        assert_eq!(pick("2", None, true, false, true, "speaker"), None);
        assert_eq!(pick("2", None, true, true, true, "1"), None);
    }
}
