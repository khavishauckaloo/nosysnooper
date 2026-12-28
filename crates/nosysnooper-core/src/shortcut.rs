//! Keyboard shortcuts, written the way GNOME writes them: `<Control><Alt>v`.

/// One spelling per shortcut. `None` if it is not one that may be used: it
/// needs Ctrl, Alt or Super, and a letter, a digit or F1 to F12.
pub fn canonical(text: &str) -> Option<String> {
    let mut rest = text.trim();
    let mut held = [false; 4];
    while let Some(tail) = rest.strip_prefix('<') {
        let (name, after) = tail.split_once('>')?;
        let at = match name.to_ascii_lowercase().as_str() {
            "control" | "ctrl" | "primary" => 0,
            "alt" => 1,
            "shift" => 2,
            "super" => 3,
            _ => return None,
        };
        held[at] = true;
        rest = after;
    }
    let key = rest.to_ascii_lowercase();
    let single = key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric());
    let function = key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=12).contains(n));
    let key = match function {
        Some(n) => format!("F{n}"),
        None if single => key,
        None => return None,
    };
    if !(held[0] || held[1] || held[3]) {
        return None;
    }
    let names = ["<Control>", "<Alt>", "<Shift>", "<Super>"];
    Some(names.iter().zip(held).filter(|(_, on)| *on).map(|(n, _)| *n).collect::<String>() + &key)
}

#[cfg(test)]
mod tests {
    use super::canonical;

    #[test]
    fn one_spelling_and_a_modifier_is_required() {
        assert_eq!(canonical("<Alt><Primary>V").as_deref(), Some("<Control><Alt>v"));
        assert_eq!(canonical("<Super>f5").as_deref(), Some("<Super>F5"));
        for bad in ["v", "<Shift>v", "<Control>", "<Control>Return", "<Hyper>v", "<Control>F13", ""] {
            assert_eq!(canonical(bad), None, "{bad}");
        }
    }
}
