//! os-release(5): which Linux distribution this is, for the diagnostic
//! report and for naming the package manager in an install hint.

/// The host's os-release, `/usr/lib/os-release` being where it lives when
/// `/etc` has no copy. Neither exists on macOS or Windows.
pub(crate) fn read() -> Option<String> {
    ["/etc/os-release", "/usr/lib/os-release"]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
}

/// `key`'s value, when it is set and not empty. Values are shell-quoted, and
/// a backslash escapes the next character.
pub(crate) fn field(os_release: &str, key: &str) -> Option<String> {
    os_release.lines().find_map(|line| {
        let value = line.trim().strip_prefix(key)?.strip_prefix('=')?;
        let value = ['"', '\'']
            .iter()
            .find_map(|quote| value.strip_prefix(*quote)?.strip_suffix(*quote))
            .unwrap_or(value);
        let mut unescaped = String::new();
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            unescaped.push(if c == '\\' { chars.next().unwrap_or(c) } else { c });
        }
        let unescaped = unescaped.trim().to_string();
        (!unescaped.is_empty()).then_some(unescaped)
    })
}
