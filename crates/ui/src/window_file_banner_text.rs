//! Text shaping for the file banner: wrapping and path labels.
//!
//! The overlay field paints one text layout without word wrapping, but it
//! honours line breaks. Wrapping here, before geometry is computed, lets the
//! panel grow to fit so a long failure is readable in full.
//!
//! Thread ownership: pure functions, callable from any thread.

use std::path::Path;

/// Break `text` into lines of at most `max_chars` characters.
///
/// Breaks after a space or a path separator when the line has one, otherwise
/// mid-word, so nothing is ever cut off.
pub(crate) fn wrap_banner_text(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(8);
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut rest: Vec<char> = paragraph.chars().collect();
        while rest.len() > max_chars {
            let break_at = rest[..max_chars]
                .iter()
                .rposition(|character| matches!(character, ' ' | '\\' | '/'))
                .map_or(max_chars, |position| position + 1);
            let tail = rest.split_off(break_at);
            lines.push(rest.iter().collect::<String>().trim_end().to_string());
            rest = tail;
        }
        lines.push(rest.into_iter().collect());
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// `path` as a person would write it, without the `\\?\` prefix Windows adds
/// to canonicalized paths.
pub(crate) fn readable_path(path: &Path) -> String {
    let text = path.display().to_string();
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}");
    }
    text.strip_prefix(r"\\?\")
        .map_or_else(|| text.clone(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_failure_wraps_without_losing_text() {
        let text = r"save failed for D:\Some Vaults\Example Vault\notes\Weekly Tasks.md: The filename, directory name, or volume label syntax is incorrect. (os error 123)";
        let lines = wrap_banner_text(text, 40);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|line| line.chars().count() <= 40));
        let squash = |value: &str| value.replace(' ', "");
        assert_eq!(squash(&lines.concat()), squash(text));
    }

    #[test]
    fn unbroken_text_is_split_and_short_text_is_untouched() {
        assert_eq!(wrap_banner_text(&"x".repeat(20), 8).len(), 3);
        assert_eq!(wrap_banner_text("Saved note.md", 40), ["Saved note.md"]);
    }

    #[test]
    fn verbatim_prefix_is_hidden() {
        assert_eq!(
            readable_path(Path::new(r"\\?\D:\Vault\a.md")),
            r"D:\Vault\a.md"
        );
        assert_eq!(
            readable_path(Path::new(r"\\?\UNC\nas\notes\a.md")),
            r"\\nas\notes\a.md"
        );
        assert_eq!(readable_path(Path::new(r"D:\Vault\a.md")), r"D:\Vault\a.md");
    }
}
