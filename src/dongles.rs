//! 꽂혀 있는 INZONE Buds 동글을 찾고, Windows 소리 장치와 짝짓는다.

use crate::protocol::REPORT_SIZE;
use std::collections::HashMap;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_IDW, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW,
    CR_SUCCESS,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetHidGuid, HidD_GetPreparsedData,
    HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_core::{HSTRING, Owned, PCWSTR};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dongle {
    pub hid_path: String,
    /// 동글의 USB 장치 ID. 두 대를 구분하는 열쇠다.
    pub usb_id: String,
    /// 소리 설정에서 붙인 이름
    pub sound_name: Option<String>,
    /// 출력 장치 ID. 소리 설정에서 꺼 두었으면 `None`.
    pub endpoint: Option<String>,
}

pub fn find() -> Vec<Dongle> {
    let mut sounds = sounds();
    let mut found: Vec<Dongle> = hid_paths()
        .into_iter()
        .filter(|path| path.to_ascii_lowercase().contains("vid_054c&pid_0ec2"))
        .filter(|path| is_control_channel(path))
        .filter_map(|hid_path| {
            // \\?\HID#VID..#instance#{guid} → HID\VID..\instance. 그 위가 MI_05, 그 위가 동글이다.
            let mut parts = hid_path.strip_prefix(r"\\?\")?.split('#');
            let id = [parts.next()?, parts.next()?, parts.next()?].join(r"\");
            let usb_id = ancestor(&id, 2)?;
            let (sound_name, endpoint) = sounds.remove(&usb_id).unwrap_or_default();
            Some(Dongle {
                hid_path,
                usb_id,
                sound_name,
                endpoint,
            })
        })
        .collect();
    found.sort_by_key(|d| {
        (
            d.sound_name.is_none(),
            d.sound_name.clone(),
            d.usb_id.clone(),
        )
    });
    found
}

/// 동글에는 HID 창구가 다섯 개 있고 그중 배터리를 묻는 것은 하나다.
fn is_control_channel(path: &str) -> bool {
    let name = HSTRING::from(path);
    // SAFETY: 접근 권한 0으로 열어 정보만 읽는다. 핸들은 Owned가, 분석 데이터는 아래에서 한 번 해제한다.
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let none = FILE_FLAGS_AND_ATTRIBUTES(0);
        let Ok(handle) = CreateFileW(
            PCWSTR(name.as_ptr()),
            0,
            share,
            None,
            OPEN_EXISTING,
            none,
            None,
        ) else {
            return false;
        };
        let handle = Owned::new(handle);
        let mut data = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(*handle, &mut data) {
            return false;
        }
        let mut caps = HIDP_CAPS::default();
        let ok = HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
        let _ = HidD_FreePreparsedData(data);
        ok && (caps.UsagePage, caps.Usage) == (0xFF04, 1)
            && usize::from(caps.InputReportByteLength) == REPORT_SIZE
            && usize::from(caps.OutputReportByteLength) == REPORT_SIZE
    }
}

/// 동글별 소리 출력 장치의 이름과 ID
fn sounds() -> HashMap<String, (Option<String>, Option<String>)> {
    let mut found = HashMap::new();
    let Ok(render) = windows_registry::LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render")
    else {
        return found;
    };
    for id in render.keys().into_iter().flatten() {
        let sound = || {
            let key = render.open(&id).ok()?;
            let properties = key.open("Properties").ok()?;
            let device = properties
                .get_string("{b3f8fa53-0004-438e-9003-51a46e139bfc},2")
                .ok()?;
            let name = properties
                .get_string("{a45c254e-df1c-4efd-8020-67d146a850e0},2")
                .ok();
            // 게임 쪽(MI_03)이 일반 소리 출력이다
            let usb = device.get(device.find(r"USB\VID_054C&PID_0EC2&MI_03")?..)?;
            let state = key.get_u32("DeviceState").ok()?;
            let endpoint = (state & 0x1000_000F == 1).then(|| format!("{{0.0.0.00000000}}.{id}"));
            Some((ancestor(usb, 1)?, (name, endpoint)))
        };
        found.extend(sound());
    }
    found
}

/// 꽂혀 있는 장치의 `levels` 단계 위 부모 ID
fn ancestor(id: &str, levels: u32) -> Option<String> {
    let id = HSTRING::from(id);
    let mut node = 0;
    let mut buffer = [0; 256];
    // SAFETY: 문자열과 출력 변수는 호출 동안 살아 있고 버퍼 크기는 슬라이스가 전한다.
    unsafe {
        if CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL)
            != CR_SUCCESS
        {
            return None;
        }
        for _ in 0..levels {
            let mut parent = 0;
            if CM_Get_Parent(&mut parent, node, 0) != CR_SUCCESS {
                return None;
            }
            node = parent;
        }
        if CM_Get_Device_IDW(node, &mut buffer, 0) != CR_SUCCESS {
            return None;
        }
    }
    strings(&buffer).into_iter().next()
}

fn hid_paths() -> Vec<String> {
    // SAFETY: 크기를 먼저 물어 그만큼 잡은 버퍼에 받는다. 그 사이 늘었으면 오류가 나고 다음 확인 때 다시 찾는다.
    unsafe {
        let guid = HidD_GetHidGuid();
        let present = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
        let mut size = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut size, &guid, None, present) != CR_SUCCESS {
            return Vec::new();
        }
        let mut buffer = vec![0; size as usize];
        if CM_Get_Device_Interface_ListW(&guid, None, &mut buffer, present) != CR_SUCCESS {
            return Vec::new();
        }
        strings(&buffer)
    }
}

/// 0으로 끝나는 문자열들이 이어진 버퍼를 나눈다.
fn strings(buffer: &[u16]) -> Vec<String> {
    buffer
        .split(|c| *c == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}
