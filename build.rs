//! 실행 파일에 아이콘과 버전 정보를 넣는다. GPUI는 창 아이콘으로 리소스 1번을 쓴다.
//! 매니페스트(DPI·긴 경로)는 GPUI가 넣으므로 여기서 또 넣으면 링크가 충돌한다.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=assets/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        if std::path::Path::new("assets/app.ico").exists() {
            res.set_icon_with_id("assets/app.ico", "1");
        }
        res.set_language(0x0412); // 한국어
        // 작업 관리자와 파일 속성에 보이는 이름
        let name = std::env::var("CARGO_PKG_DESCRIPTION")?;
        res.set("ProductName", &name).set("FileDescription", &name);
        res.compile()?;
    }
    Ok(())
}
