//! File and folder names: what Windows accepts, and how to keep them unique.

/// Characters Windows refuses in a file name. The rename field shows this exact list.
pub const FORBIDDEN: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// Longest name NTFS stores, in UTF-16 units.
const MAX_UNITS: usize = 255;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    Empty,
    ForbiddenChar,
    TrailingDot,
    Reserved,
    TooLong,
}

/// A name that is safe to join onto a directory path: one component, nothing Windows
/// would reject or silently rewrite. Outside text becomes an `ItemName` here or nowhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemName(String);

impl ItemName {
    pub fn parse(raw: &str) -> Result<Self, NameError> {
        let name = raw.trim();
        if name.is_empty() {
            return Err(NameError::Empty);
        }
        if name.chars().any(|c| c.is_control() || FORBIDDEN.contains(&c)) {
            return Err(NameError::ForbiddenChar);
        }
        if name.ends_with('.') {
            return Err(NameError::TrailingDot);
        }
        if is_reserved(name) {
            return Err(NameError::Reserved);
        }
        if name.encode_utf16().count() > MAX_UNITS {
            return Err(NameError::TooLong);
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

/// DOS device names stay reserved with any extension: `NUL.txt` still opens the device.
fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |prefix: &str| stem.strip_prefix(prefix).is_some_and(|rest| matches!(rest.as_bytes(), [b'1'..=b'9']));
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

/// Splits `Отчёт.docx` into `("Отчёт", ".docx")`. A leading dot is part of the stem.
pub fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// Windows compares names without regard to case.
pub fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `desired` if it is free, otherwise `Имя (2).txt`, `Имя (3).txt`, and so on.
pub fn unique_name(desired: &str, is_taken: impl Fn(&str) -> bool) -> String {
    if !is_taken(desired) {
        return desired.to_owned();
    }
    let (stem, ext) = split_ext(desired);
    (2u32..).map(|n| format!("{stem} ({n}){ext}")).find(|candidate| !is_taken(candidate)).unwrap_or_else(|| desired.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_names_pass_and_are_trimmed() {
        assert_eq!(ItemName::parse("  Отчёт за год.docx ").map(ItemName::into_string), Ok("Отчёт за год.docx".into()));
    }

    #[test]
    fn every_forbidden_character_is_rejected() {
        for c in FORBIDDEN {
            assert_eq!(ItemName::parse(&format!("a{c}b")), Err(NameError::ForbiddenChar), "{c}");
        }
        assert_eq!(ItemName::parse("tab\there"), Err(NameError::ForbiddenChar));
    }

    #[test]
    fn names_that_escape_the_folder_are_rejected() {
        assert_eq!(ItemName::parse(".."), Err(NameError::TrailingDot));
        assert_eq!(ItemName::parse("."), Err(NameError::TrailingDot));
        assert_eq!(ItemName::parse("..\\evil"), Err(NameError::ForbiddenChar));
    }

    #[test]
    fn blank_names_are_rejected() {
        assert_eq!(ItemName::parse("   "), Err(NameError::Empty));
    }

    #[test]
    fn device_names_are_reserved_with_any_extension_and_case() {
        for name in ["CON", "nul", "Aux.txt", "com1", "LPT9.log", "prn"] {
            assert_eq!(ItemName::parse(name), Err(NameError::Reserved), "{name}");
        }
        for name in ["CONSOLE", "COM0", "COM10", "nullable.rs"] {
            assert!(ItemName::parse(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn overlong_names_are_rejected() {
        assert!(ItemName::parse(&"я".repeat(255)).is_ok());
        assert_eq!(ItemName::parse(&"я".repeat(256)), Err(NameError::TooLong));
    }

    #[test]
    fn extension_splits_at_the_last_dot_but_not_a_leading_one() {
        assert_eq!(split_ext("a.tar.gz"), ("a.tar", ".gz"));
        assert_eq!(split_ext(".gitignore"), (".gitignore", ""));
        assert_eq!(split_ext("README"), ("README", ""));
    }

    #[test]
    fn a_free_name_is_kept() {
        assert_eq!(unique_name("Новая папка", |_| false), "Новая папка");
    }

    #[test]
    fn a_taken_name_gets_the_first_free_number_before_the_extension() {
        let taken = ["Отчёт.docx", "Отчёт (2).docx"];
        let name = unique_name("Отчёт.docx", |n| taken.iter().any(|t| same_name(t, n)));
        assert_eq!(name, "Отчёт (3).docx");
    }

    #[test]
    fn names_differing_only_by_case_collide() {
        assert!(same_name("Фото.JPG", "фото.jpg"));
        assert!(!same_name("Фото.jpg", "Фото.png"));
    }
}
