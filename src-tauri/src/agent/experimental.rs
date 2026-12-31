//! Switch on experimental options in the text of a case, without touching anything else in it.

/// The member that every application uses for this.
const FIELD: &str = "allow_experimental";

/// The changed text, or why Studio leaves it to the user.
pub fn switch_on(text: &str) -> Result<String, &'static str> {
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let start = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let mut at = start;
    let mut insert_at = None;
    for line in text[start..].split_inclusive('\n') {
        let here = at;
        at += line.len();
        let bare = line.trim_end();
        let is_field = bare
            .strip_prefix(FIELD)
            .is_some_and(|rest| rest.trim_start().starts_with(':'));
        if is_field {
            let value_at = line.find(':').unwrap_or(0) + 1;
            let value = bare[value_at..].split(" #").next().unwrap_or("").trim();
            return match value {
                "true" | "True" | "TRUE" => Err("The case allows experimental options already."),
                "false" | "False" | "FALSE" => {
                    let from = here + value_at + line[value_at..].find(value).unwrap_or(0);
                    let to = from + value.len();
                    Ok(format!("{}true{}", &text[..from], &text[to..]))
                }
                _ => Err(UNUSUAL),
            };
        }
        if bare.starts_with(['"', '\'']) && bare[1..].starts_with(FIELD) {
            return Err(UNUSUAL);
        }
        if insert_at.is_none() && is_first_member(bare)? {
            insert_at = Some(here);
        }
    }
    let at = insert_at.ok_or(UNUSUAL)?;
    Ok(format!(
        "{}{FIELD}: true{ending}{}",
        &text[..at],
        &text[at..]
    ))
}

const UNUSUAL: &str = "The case is written in a form that Studio does not change by itself. \
                       The user can add the line allow_experimental: true.";

/// True at the first member of the case. Comments, blank lines and the start mark come before it.
fn is_first_member(line: &str) -> Result<bool, &'static str> {
    if line.is_empty() || line.starts_with('#') || line == "---" || line.starts_with("--- #") {
        return Ok(false);
    }
    let plain = line.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && line.split_once(':').is_some_and(|(name, _)| {
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ' ')
        });
    if plain {
        Ok(true)
    } else {
        Err(UNUSUAL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_switch_changes() {
        for (before, after) in [
            ("name: a\n", "allow_experimental: true\nname: a\n"),
            (
                "# notes\n\n---\nname: a # x\nb: 1\n",
                "# notes\n\n---\nallow_experimental: true\nname: a # x\nb: 1\n",
            ),
            (
                "name: a\nallow_experimental: false  # why\n",
                "name: a\nallow_experimental: true  # why\n",
            ),
            ("name: a\r\n", "allow_experimental: true\r\nname: a\r\n"),
            (
                "\u{feff}name: a\n",
                "\u{feff}allow_experimental: true\nname: a\n",
            ),
            (
                "a:\n  allow_experimental: false\n",
                "allow_experimental: true\na:\n  allow_experimental: false\n",
            ),
        ] {
            assert_eq!(switch_on(before).as_deref(), Ok(after), "{before:?}");
        }
    }

    #[test]
    fn a_case_in_another_form_is_left_to_the_user() {
        for text in [
            "",
            "# only notes\n",
            "{name: a}\n",
            "\"allow_experimental\": false\nname: a\n",
            "name: a\n'allow_experimental': false\n",
            "allow_experimental: maybe\n",
            "allow_experimental: true\n",
            "%YAML 1.2\n---\nname: a\n",
        ] {
            assert!(switch_on(text).is_err(), "{text:?}");
        }
    }
}
