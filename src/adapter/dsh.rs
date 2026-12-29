use std::path::Path;

pub(super) fn is_topic(path: &Path) -> bool {
    let Some(topic) = path.to_str().and_then(|name| name.strip_suffix(".md")) else {
        return false;
    };
    let daily = topic.len() == 10
        && topic.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    !topic.is_empty()
        && !topic.starts_with('.')
        && !daily
        && !topic.eq_ignore_ascii_case("memory")
        && !topic.eq_ignore_ascii_case("profile")
}
