//! 새 버전으로 바뀐 뒤 한 번 보여 주는 변경사항. CHANGELOG.md를 그대로 담아 쓴다.

const ALL: &str = include_str!("../CHANGELOG.md");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Title(String),
    /// 굵게 적은 이름(있으면)과 설명
    Item(Option<String>, String),
}

/// 한 버전에서 달라진 점. 적어 두지 않았으면 비어 있다.
pub fn of(version: &str) -> Vec<Line> {
    let title = format!("## {version}");
    let mut lines = ALL.lines().skip_while(|line| line.trim_end() != title);
    lines.next();
    lines
        .take_while(|line| !line.starts_with("## "))
        .filter_map(|line| {
            if let Some(title) = line.strip_prefix("### ") {
                return Some(Line::Title(title.trim().to_owned()));
            }
            let item = line.strip_prefix("- ")?;
            let named = item.strip_prefix("**").and_then(|i| i.split_once("**: "));
            let (name, about) = match named {
                Some((name, about)) => (Some(name.to_owned()), about),
                None => (None, item),
            };
            let about = about.replace("**", "").replace('`', "");
            Some(Line::Item(name, about.trim().to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_version_has_its_notes() {
        let notes = of(env!("CARGO_PKG_VERSION"));
        assert!(notes.iter().any(|l| matches!(l, Line::Item(..))));
        assert!(of("0.0.0").is_empty());
        let first = of("1.4.0");
        assert_eq!(first[0], Line::Title("새 기능".into()));
        assert!(matches!(&first[1], Line::Item(Some(name), _) if name == "자동 업데이트"));
        assert_eq!(first.len(), 5);
    }
}
