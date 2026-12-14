//! Variables in saved scripts, written `{name}`.

use std::collections::HashMap;

/// The language of a shell, as far as quotes go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    Posix,
    PowerShell,
}

impl Syntax {
    /// Makes the next character an ordinary one.
    fn escape(self) -> char {
        match self {
            Self::Posix => '\\',
            Self::PowerShell => '`',
        }
    }
}

/// A piece of a script, with the quotes surrounding it.
enum Piece<'a> {
    Text(&'a str),
    Variable { name: &'a str, quotes: Quotes },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quotes {
    None,
    Single,
    Double,
}

/// Names of the variables of a script, in order of appearance.
pub fn variables(script: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for piece in split(script, Syntax::Posix) {
        if let Piece::Variable { name, .. } = piece
            && !names.iter().any(|known| known == name)
        {
            names.push(name.to_owned());
        }
    }
    names
}

/// Replaces variables by their values. A value always reaches the program as
/// the text that was typed, whatever characters it contains; variables without
/// a value are left as they are.
pub fn render(script: &str, values: &HashMap<String, String>, syntax: Syntax) -> String {
    split(script, syntax)
        .into_iter()
        .map(|piece| match piece {
            Piece::Text(text) => text.to_owned(),
            Piece::Variable { name, quotes } => values.get(name).map_or_else(
                || format!("{{{name}}}"),
                |value| match syntax {
                    Syntax::Posix => quote(value, quotes),
                    Syntax::PowerShell => quote_for_powershell(value, quotes),
                },
            ),
        })
        .collect()
}

fn split(script: &str, syntax: Syntax) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut quotes = Quotes::None;
    let mut text_start = 0;
    let mut previous = None;
    let mut characters = script.char_indices();
    while let Some((index, character)) = characters.next() {
        match (character, quotes) {
            (_, Quotes::None | Quotes::Double) if character == syntax.escape() => {
                previous = characters.next().map(|(_, escaped)| escaped);
                continue;
            }
            ('\'', Quotes::None) => quotes = Quotes::Single,
            ('"', Quotes::None) => quotes = Quotes::Double,
            ('\'', Quotes::Single) | ('"', Quotes::Double) => quotes = Quotes::None,
            // `${name}` belongs to the shell and `{{name}}` to Docker.
            ('{', _) if !matches!(previous, Some('$' | '{')) => {
                if let Some(name) = variable_at(&script[index..]) {
                    pieces.push(Piece::Text(&script[text_start..index]));
                    pieces.push(Piece::Variable { name, quotes });
                    text_start = index + name.len() + 2;
                    // Names are ASCII: skip the rest of it and the brace.
                    characters.nth(name.len());
                    previous = Some('}');
                    continue;
                }
            }
            _ => {}
        }
        previous = Some(character);
    }
    pieces.push(Piece::Text(&script[text_start..]));
    pieces
}

/// The name when `text` starts with `{name}`.
fn variable_at(text: &str) -> Option<&str> {
    let (name, _) = text.strip_prefix('{')?.split_once('}')?;
    let valid = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    valid.then_some(name)
}

/// Writes a value so that a shell reads it as one word.
pub(crate) fn quote_word(value: &str) -> String {
    quote(value, Quotes::None)
}

/// Quotes a folder, except for the `~` the remote shell has to replace.
pub(crate) fn quote_folder(folder: &str) -> String {
    match folder.strip_prefix("~/") {
        _ if folder.is_empty() || folder == "~" => "~".to_owned(),
        Some("") => "~".to_owned(),
        Some(rest) => format!("~/{}", quote_word(rest)),
        // A leading dash would be an option.
        None if folder.starts_with('-') => quote_word(&format!("./{folder}")),
        None => quote_word(folder),
    }
}

/// Runs a script with the environment of the user's terminals: commands sent
/// over SSH do not read the files that set it.
pub(crate) fn in_user_shell(script: &str) -> String {
    format!("exec \"$SHELL\" -lic {}", quote_word(script))
}

fn quote(value: &str, quotes: Quotes) -> String {
    match quotes {
        Quotes::Single => value.replace('\'', r"'\''"),
        Quotes::Double => {
            let mut quoted = String::with_capacity(value.len());
            for character in value.chars() {
                if matches!(character, '"' | '\\' | '$' | '`') {
                    quoted.push('\\');
                }
                quoted.push(character);
            }
            quoted
        }
        Quotes::None => {
            let plain = !value.is_empty()
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_./:@%+=,".contains(&b));
            if plain {
                value.to_owned()
            } else {
                format!("'{}'", value.replace('\'', r"'\''"))
            }
        }
    }
}

/// PowerShell takes typographic quotes for ordinary ones.
fn quote_for_powershell(value: &str, quotes: Quotes) -> String {
    let single = |c: char| matches!(c, '\'' | '\u{2018}'..='\u{201b}');
    let double = |c: char| matches!(c, '"' | '\u{201c}'..='\u{201e}');
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:\\".contains(c);
    let mut quoted = String::with_capacity(value.len() + 2);
    match quotes {
        Quotes::None if !value.is_empty() && value.chars().all(plain) => quoted.push_str(value),
        Quotes::None => {
            quoted.push('\'');
            quoted.push_str(&quote_for_powershell(value, Quotes::Single));
            quoted.push('\'');
        }
        Quotes::Single => {
            for character in value.chars() {
                if single(character) {
                    quoted.push(character);
                }
                quoted.push(character);
            }
        }
        Quotes::Double => {
            for character in value.chars() {
                if double(character) || matches!(character, '$' | '`') {
                    quoted.push('`');
                }
                quoted.push(character);
            }
        }
    }
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_folders_except_for_the_home() {
        assert_eq!(quote_folder("~/my app"), "~/'my app'");
        assert_eq!(quote_folder("~"), "~");
        assert_eq!(quote_folder("/srv/$(reboot)"), "'/srv/$(reboot)'");
        assert_eq!(quote_folder("-x"), "./-x");
    }

    fn rendered(script: &str, value: &str) -> String {
        render_for(Syntax::Posix, script, value)
    }

    fn render_for(syntax: Syntax, script: &str, value: &str) -> String {
        let values = HashMap::from([("x".to_owned(), value.to_owned())]);
        render(script, &values, syntax)
    }

    #[test]
    fn values_stay_a_single_word_in_powershell() {
        let rendered = |script, value| render_for(Syntax::PowerShell, script, value);
        assert_eq!(rendered(r"cd C:\work\{x}", "shop"), r"cd C:\work\shop");
        assert_eq!(rendered("cd {x}", r"C:\my app"), r"cd 'C:\my app'");
        assert_eq!(rendered("echo {x}", "it's; ls"), "echo 'it''s; ls'");
        assert_eq!(rendered("echo {x}", "a’; ls"), "echo 'a’’; ls'");
        assert_eq!(rendered("echo {x}", ""), "echo ''");
        assert_eq!(rendered(r"echo '\{x}'", "it's $1"), r"echo '\it''s $1'");
        assert_eq!(rendered(r#"echo "{x}""#, "$a\"b`"), "echo \"`$a`\"b``\"");
    }

    #[test]
    fn lists_variables_once_in_order() {
        let script = "cd /opt/{project} && docker compose logs {service} # {project}";
        assert_eq!(variables(script), ["project", "service"]);
    }

    #[test]
    fn leaves_the_braces_of_other_languages_alone() {
        for script in [
            "echo ${HOME}",
            "docker ps --format '{{json .ID}} {{ID}}'",
            "awk '{ print $1 }'",
            "mv a.{txt,md} b",
            "find . -exec ls {} +",
            r"echo \{x}",
            "echo é{",
        ] {
            assert!(variables(script).is_empty(), "{script}");
            assert_eq!(rendered(script, "v"), script);
        }
    }

    #[test]
    fn values_stay_a_single_word() {
        assert_eq!(rendered("cd /opt/{x}", "book-shop"), "cd /opt/book-shop");
        assert_eq!(rendered("cd /opt/{x}", "a b; ls"), "cd /opt/'a b; ls'");
        assert_eq!(rendered("echo {x}", ""), "echo ''");
        assert_eq!(rendered("echo {x}", "it's"), r"echo 'it'\''s'");
        assert_eq!(rendered("echo '{x}'", "it's $1"), r"echo 'it'\''s $1'");
        assert_eq!(rendered(r#"echo "{x}""#, r#"$a"b"#), r#"echo "\$a\"b""#);
        assert_eq!(rendered("é{x}{x}é", "1"), "é11é");
    }

    #[test]
    fn keeps_variables_without_a_value() {
        assert_eq!(rendered("{x} {y}", "1"), "1 {y}");
    }
}
