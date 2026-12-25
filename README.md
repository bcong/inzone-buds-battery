# INZONE Buds Battery

소니 INZONE Buds 여러 대의 배터리를 한 창에서 동시에 보여 주는 Windows용 프로그램입니다. INZONE Hub는 한 번에 한 대만 보여 주지만, 이 프로그램은 PC에 꽂힌 USB 동글을 모두 읽습니다.

![배터리 창](docs/screenshot.png)

## 기능

- 동글 개수 제한 없이 왼쪽, 오른쪽, 케이스 배터리를 함께 표시
- 새로 연결한 버즈로 Windows 소리 출력을 자동 전환
- 시간당 배터리 소모량 표시 (1%씩 두 번 줄어든 뒤부터)
- 케이스에서 충전된 양과 걸린 시간 측정, 이어폰 색상 표시
- 버즈 이름 바꾸기 (기본값은 Windows 소리 장치 이름)
- 이어폰이 꺼져 있으면 마지막으로 읽은 값을 흐리게 표시

## 사용법

1. [Releases](../../releases/latest)에서 `inzone-battery.exe`를 받아 원하는 폴더에 둡니다.
2. 실행합니다. 설치할 필요가 없고 INZONE Hub와 함께 켜 두어도 됩니다.

서명되지 않은 파일이라 Windows SmartScreen 경고가 뜰 수 있습니다. 직접 빌드해서 써도 됩니다.

| 하고 싶은 일 | 방법 |
|---|---|
| 창 옮기기 | 창을 끌기 |
| 이름 바꾸기 | 이름을 클릭하고 입력한 뒤 Enter. 비우면 기본 이름으로 돌아감 |
| 창 숨기기, 다시 보기 | 작업 표시줄 아이콘 클릭 |
| 자동 전환, 항상 위, 시작 시 실행, 종료 | 창이나 아이콘을 오른쪽 클릭 |

설정은 실행 파일 옆의 `settings.json`에 저장됩니다. 지우면 처음 상태로 돌아갑니다.

## 알아 둘 점

- **INZONE Buds(WF-G700N, USB `054C:0EC2`)** 전용입니다. INZONE H 시리즈는 지원하지 않습니다.
- 이어폰은 케이스에 넣으면 무선이 꺼져 충전 중이라는 신호를 보내지 못합니다. 그래서 다시 꺼냈을 때 오른 양으로 충전 속도를 재고, 다음부터는 케이스 안의 예상 배터리를 보여 줍니다.
- 케이스 배터리는 이어폰을 케이스에 넣을 때 갱신되는 값입니다.
- 색상은 소니 기기의 색 번호로 구분합니다. 모르는 번호면 표시하지 않습니다.
- 버즈에는 읽기 요청만 보내며 설정이나 펌웨어를 바꾸지 않습니다. 인터넷에 연결하지도 않습니다.

## 직접 빌드

[Rust](https://rustup.rs)와 Visual Studio C++ 빌드 도구, Windows SDK가 필요합니다.

```powershell
cargo build --release
```

결과는 `target\release\inzone-battery.exe`입니다. 화면은 [GPUI](https://crates.io/crates/gpui-kit)로 그립니다.

## 참여

포크해서 자유롭게 고쳐 쓰세요. 고친 내용은 Pull Request로 보내 주시면 검토 후 병합합니다. 보내기 전에 아래 명령이 통과하는지 확인해 주세요.

```powershell
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## 참고와 라이선스

통신 방식을 알아내는 데 [openinzone](https://github.com/penguinwokrs/openinzone)과 [inzone-buds-gnome](https://github.com/orkun-soylu/inzone-buds-gnome)의 문서가 도움이 됐습니다.

[MIT 라이선스](LICENSE)입니다. 소니와 관계없는 비공식 프로그램이며, Sony와 INZONE은 Sony Group Corporation의 상표입니다.
