//! How a new key or value is written: plain where the strict reader gives the same text back, else in quotes.

use crate::data::same;
use crate::strict::{Style, load};
use mm_types::{Map, Value};

fn reads_as(text: &str, want: Value) -> bool {
    load(text).is_ok_and(|(got, _)| same(&got, &want))
}

fn one(key: &str, value: Value) -> Value {
    Value::Map(Map::from_iter([(key.to_string(), value)]))
}

/// A mark that nobody sees, or that a parser may take for a line end or for the start of a file. Our reader takes some of
/// them without quotes, but YAML allows them only as an escape, and other programs refuse the whole file.
fn needs_an_escape(c: char) -> bool {
    c.is_control() && c != '\t' || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}')
}

/// Does this text without quotes stay the same text at such a place? The reader is asked, not a list of marks.
fn plain_value_works(text: &str, in_brackets: bool) -> bool {
    if text.contains(needs_an_escape) {
        return false;
    }
    let value = || Value::Text(text.to_string());
    if in_brackets {
        reads_as(&format!("{{ k: {text} }}\n"), one("k", value())) && reads_as(&format!("[{text}, {text}]\n"), Value::List(vec![value(), value()]))
    } else {
        reads_as(&format!("k: {text}\n"), one("k", value())) && reads_as(&format!("- {text}\n"), Value::List(vec![value()]))
    }
}

fn double_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // Marks that a parser may take for a line end or for the start of a file, or that no file may hold.
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}') => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The text in the quotes that the old text had, or nothing if it had none or if they cannot hold it.
fn in_the_same_quotes(text: &str, old: Style) -> Option<String> {
    match old {
        Style::DoubleQuoted => Some(double_quoted(text)),
        Style::SingleQuoted if !text.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}')) => Some(format!("'{}'", text.replace('\'', "''"))),
        _ => None,
    }
}

/// A new key. `old` is the style of the key that it replaces.
pub(crate) fn key(name: &str, old: Style, in_brackets: bool) -> String {
    in_the_same_quotes(name, old).unwrap_or_else(|| {
        let line = if in_brackets { format!("{{ {name}: 1 }}\n") } else { format!("{name}: 1\n") };
        if !name.contains(needs_an_escape) && reads_as(&line, one(name, Value::Int(1))) { name.to_string() } else { double_quoted(name) }
    })
}

/// A new value, always on one line. `old` is the style of the value that it replaces.
pub(crate) fn value(value: &Value, old: Style, in_brackets: bool) -> String {
    match value {
        Value::Bool(b) => b.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Dec(d) if d.scale() == 0 => format!("{d}.0"),
        Value::Dec(d) => d.to_string(),
        Value::Text(text) => in_the_same_quotes(text, old).unwrap_or_else(|| if plain_value_works(text, in_brackets) { text.clone() } else { double_quoted(text) }),
        Value::List(items) => format!("[{}]", items.iter().map(|item| self::value(item, Style::Plain, true)).collect::<Vec<_>>().join(", ")),
        Value::Map(map) if map.is_empty() => "{}".into(),
        Value::Map(map) => format!("{{ {} }}", map.iter().map(|(name, value)| entry(name, value, true)).collect::<Vec<_>>().join(", ")),
    }
}

/// `key: value`, on one line.
pub(crate) fn entry(name: &str, value: &Value, in_brackets: bool) -> String {
    format!("{}: {}", key(name, Style::Plain, in_brackets), self::value(value, Style::Plain, in_brackets))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Texts that a person may type and that some parser reads as something else.
    const TEXTS: [&str; 46] = [
        "",
        " ",
        " a",
        "a ",
        "yes",
        "~",
        "null",
        "0x1F",
        "010",
        "1e3",
        "12:30",
        "2026-06-01",
        "-",
        "- a",
        "--- a",
        "---",
        "...",
        "? a",
        "?",
        ":",
        ": a",
        "a:",
        "a: b",
        "a #b",
        "#",
        "a#b",
        "|",
        ">-",
        "@a",
        "`a",
        "%a",
        "&a",
        "*a",
        "!a",
        "'a'",
        "\"a",
        "a, b",
        "[a",
        "a]",
        "{}",
        "a\nb",
        "a\tb",
        "a\\n",
        "\u{1}",
        "\u{85}\u{2028}",
        "🤖 é",
    ];

    #[test]
    fn every_text_comes_back_from_every_place() {
        for text in TEXTS {
            for old in [Style::Plain, Style::SingleQuoted, Style::DoubleQuoted] {
                let wanted = Value::Text(text.into());
                let (block, line) = (value(&wanted, old, false), value(&wanted, old, true));
                assert!(reads_as(&format!("k: {block} # c\n"), one("k", wanted.clone())), "{text:?} as {block}");
                assert!(reads_as(&format!("{{ k: {line} }} # c\n"), one("k", wanted.clone())), "{text:?} as {line}");
                for (brackets, key) in [(false, key(text, old, false)), (true, key(text, old, true))] {
                    let whole = if brackets { format!("{{ {key}: x }}\n") } else { format!("{key}: x\n") };
                    assert!(reads_as(&whole, one(text, "x".into())), "{text:?} as key {key}");
                }
            }
        }
    }

    #[test]
    fn marks_that_nobody_sees_are_written_as_an_escape() {
        let controls = (0..=0x1f).chain([0x7f, 0x85, 0x2028, 0x2029, 0xfeff]).filter(|n| *n != 0x9).filter_map(char::from_u32);
        for mark in controls {
            for text in [format!("{mark}"), format!("{mark}ab"), format!("a{mark}b"), format!("ab{mark}")] {
                for in_brackets in [false, true] {
                    let line = entry(&text, &text.as_str().into(), in_brackets);
                    assert!(!line.contains(mark), "{line:?}");
                    let whole = if in_brackets { format!("{{ {line} }}\n") } else { format!("{line}\n") };
                    assert!(reads_as(&whole, one(&text, text.as_str().into())), "{whole:?}");
                }
            }
        }
    }

    #[test]
    fn quotes_only_where_they_are_needed() {
        for (text, block, line) in [
            ("5Hz", "5Hz", "5Hz"),
            ("a, b", "a, b", "\"a, b\""),
            ("a.uart", "a.uart", "a.uart"),
            ("80%", "80%", "80%"),
            ("x?", "x?", "\"x?\""),
            ("x:y", "x:y", "x:y"),
            ("1", "\"1\"", "\"1\""),
        ] {
            assert_eq!((value(&text.into(), Style::Plain, false).as_str(), value(&text.into(), Style::Plain, true).as_str()), (block, line));
        }
        let number = |text: &str| load(&format!("k: {text}\n")).unwrap().0.get("k").unwrap().clone();
        for (text, want) in [("5.0", "5.0"), ("-0.50", "-0.50"), ("0x1F", "31"), ("true", "true")] {
            assert_eq!(value(&number(text), Style::DoubleQuoted, true), want);
        }
        assert_eq!(value(&Value::Dec(mm_types::Decimal::from(5)), Style::Plain, true), "5.0");
    }
}
