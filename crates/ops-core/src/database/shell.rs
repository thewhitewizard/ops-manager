//! The part of the MongoDB shell language that Ops Manager understands.
//!
//! Enough to type what one types in `mongosh`, such as
//! `db.books.find({ year: { $gt: 2000 } }).sort({ year: -1 }).limit(5)`,
//! `use shop` or `show collections`. Values are written as in the shell, with
//! `ObjectId("…")`, `ISODate("…")` and the like. No JavaScript runs: anything
//! else is refused, with where it was found.

use std::fmt::Write as _;

use mongodb::bson::{
    Binary, Bson, DateTime, Document, Regex, Timestamp, oid::ObjectId, spec::BinarySubtype,
};

/// What could not be read, and where: a byte offset in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub at: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    /// `use shop`: the database `db` stands for, from then on.
    Use {
        database: String,
        at: usize,
    },
    Show {
        what: Show,
        at: usize,
    },
    Call(Call),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    Databases,
    Collections,
}

/// A method of a database or of a collection, and the calls chained after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    /// Named by `getSiblingDB`; the current one otherwise.
    pub database: Option<String>,
    /// None for a method of the database itself.
    pub collection: Option<String>,
    pub method: Named,
    /// Such as `.sort({ year: -1 })`.
    pub modifiers: Vec<Named>,
}

/// A method and what it was given.
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub name: String,
    pub at: usize,
    pub arguments: Vec<Bson>,
}

impl Statement {
    pub fn at(&self) -> usize {
        match self {
            Self::Use { at, .. } | Self::Show { at, .. } => *at,
            Self::Call(call) => call.method.at,
        }
    }
}

pub fn parse(text: &str) -> Result<Vec<Statement>, ParseError> {
    let mut parser = Parser { text, at: 0 };
    let mut statements = Vec::new();
    loop {
        parser.skip();
        if parser.eat(';') {
            continue;
        }
        if parser.done() {
            return Ok(statements);
        }
        statements.push(parser.statement()?);
    }
}

/// Reads one value, such as a filter typed in a dialog.
pub fn parse_value(text: &str) -> Result<Bson, ParseError> {
    let mut parser = Parser { text, at: 0 };
    let value = parser.value()?;
    parser.skip();
    if parser.done() {
        Ok(value)
    } else {
        Err(parser.error("Nothing should follow the value"))
    }
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn done(&self) -> bool {
        self.at >= self.text.len()
    }

    fn bump(&mut self) {
        if let Some(character) = self.peek() {
            self.at += character.len_utf8();
        }
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn error(&self, message: impl Into<String>) -> ParseError {
        ParseError {
            message: message.into(),
            at: self.at,
        }
    }

    fn expect(&mut self, expected: char) -> Result<(), ParseError> {
        self.skip();
        if self.eat(expected) {
            Ok(())
        } else {
            Err(self.error(format!("Expected “{expected}” here")))
        }
    }

    /// Skips spaces and comments.
    fn skip(&mut self) {
        loop {
            let rest = self.rest();
            let trimmed = rest.trim_start();
            let spaces = rest.len() - trimmed.len();
            let comment = if trimmed.starts_with("//") {
                trimmed.find('\n').unwrap_or(trimmed.len())
            } else if trimmed.starts_with("/*") {
                trimmed.find("*/").map_or(trimmed.len(), |end| end + 2)
            } else {
                0
            };
            self.at += spaces + comment;
            if comment == 0 {
                return;
            }
        }
    }

    fn identifier(&mut self) -> Option<String> {
        let rest = self.rest();
        let mut characters = rest.char_indices();
        match characters.next() {
            Some((_, first)) if first.is_alphabetic() || first == '_' || first == '$' => {}
            _ => return None,
        }
        let end = characters
            .find(|(_, c)| !(c.is_alphanumeric() || *c == '_' || *c == '$'))
            .map_or(rest.len(), |(index, _)| index);
        let word = rest[..end].to_owned();
        self.at += end;
        Some(word)
    }

    fn statement(&mut self) -> Result<Statement, ParseError> {
        let at = self.at;
        let word = self.identifier().unwrap_or_default();
        match word.as_str() {
            "use" => {
                self.skip_spaces();
                let name = self.word();
                if name.is_empty() {
                    return Err(self.error("Name the database to use"));
                }
                Ok(Statement::Use { database: name, at })
            }
            "show" => {
                self.skip_spaces();
                let what_at = self.at;
                let what = match self.word().as_str() {
                    "dbs" | "databases" => Show::Databases,
                    "collections" | "tables" => Show::Collections,
                    _ => {
                        return Err(ParseError {
                            message: "Only show dbs and show collections are known".into(),
                            at: what_at,
                        });
                    }
                };
                Ok(Statement::Show { what, at })
            }
            "db" => self.call().map(Statement::Call),
            _ => Err(ParseError {
                message: "Start with db, use or show, as in db.books.find()".into(),
                at,
            }),
        }
    }

    fn skip_spaces(&mut self) {
        let rest = self.rest();
        let trimmed = rest.trim_start_matches([' ', '\t']);
        self.at += rest.len() - trimmed.len();
    }

    /// Characters up to a space or a semicolon, as `use` takes them.
    fn word(&mut self) -> String {
        let rest = self.rest();
        let end = rest
            .find(|c: char| c.is_whitespace() || c == ';')
            .unwrap_or(rest.len());
        let word = rest[..end].trim_matches(['"', '\'']).to_owned();
        self.at += end;
        word
    }

    /// What follows `db`.
    fn call(&mut self) -> Result<Call, ParseError> {
        let mut database = None;
        let mut path: Vec<String> = Vec::new();
        let method = loop {
            self.skip();
            if self.eat('[') {
                self.skip();
                path.push(self.string()?);
                self.expect(']')?;
                continue;
            }
            if !self.eat('.') {
                let wanted = if path.is_empty() {
                    "Add a collection and a method, as in db.books.find()"
                } else {
                    "Add a method, such as .find()"
                };
                return Err(self.error(wanted));
            }
            self.skip();
            let at = self.at;
            let Some(name) = self.identifier() else {
                return Err(self.error("Expected a name after the dot"));
            };
            self.skip();
            if self.peek() != Some('(') {
                path.push(name);
                continue;
            }
            let arguments = self.arguments()?;
            match name.as_str() {
                "getSiblingDB" if path.is_empty() => {
                    database = Some(text_argument(&arguments, at, "a database")?);
                }
                "getCollection" if path.is_empty() => {
                    path.push(text_argument(&arguments, at, "a collection")?);
                }
                _ => {
                    break Named {
                        name,
                        at,
                        arguments,
                    };
                }
            }
        };
        let mut modifiers = Vec::new();
        loop {
            let before = self.at;
            self.skip();
            if !self.eat('.') {
                self.at = before;
                break;
            }
            self.skip();
            let at = self.at;
            let Some(name) = self.identifier() else {
                return Err(self.error("Expected a method after the dot"));
            };
            self.skip();
            if self.peek() != Some('(') {
                return Err(self.error(format!("Call it: .{name}()")));
            }
            let arguments = self.arguments()?;
            modifiers.push(Named {
                name,
                at,
                arguments,
            });
        }
        // `db.system.users` is the collection `system.users`.
        let collection = (!path.is_empty()).then(|| path.join("."));
        Ok(Call {
            database,
            collection,
            method,
            modifiers,
        })
    }

    fn arguments(&mut self) -> Result<Vec<Bson>, ParseError> {
        self.expect('(')?;
        let mut arguments = Vec::new();
        loop {
            self.skip();
            if self.eat(')') {
                return Ok(arguments);
            }
            arguments.push(self.value()?);
            self.skip();
            if !self.eat(',') {
                self.expect(')')?;
                return Ok(arguments);
            }
        }
    }

    fn value(&mut self) -> Result<Bson, ParseError> {
        self.skip();
        let at = self.at;
        match self.peek() {
            Some('{') => self.document().map(Bson::Document),
            Some('[') => self.array(),
            Some('"' | '\'') => self.string().map(Bson::String),
            Some('/') => self.regex(),
            Some(c) if c.is_ascii_digit() || matches!(c, '-' | '+' | '.') => self.number(),
            Some(_) => {
                let Some(word) = self.identifier() else {
                    return Err(self.error("Expected a value here"));
                };
                self.named_value(&word, at)
            }
            None => Err(self.error("A value is missing at the end")),
        }
    }

    fn document(&mut self) -> Result<Document, ParseError> {
        self.expect('{')?;
        let mut document = Document::new();
        loop {
            self.skip();
            if self.eat('}') {
                return Ok(document);
            }
            let key = match self.peek() {
                Some('"' | '\'') => self.string()?,
                Some(c) if c.is_ascii_digit() => {
                    let start = self.at;
                    while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                        self.bump();
                    }
                    self.text[start..self.at].to_owned()
                }
                _ => self
                    .identifier()
                    .ok_or_else(|| self.error("Expected a field name here"))?,
            };
            self.expect(':')?;
            let value = self.value()?;
            document.insert(key, value);
            self.skip();
            if !self.eat(',') {
                self.expect('}')?;
                return Ok(document);
            }
        }
    }

    fn array(&mut self) -> Result<Bson, ParseError> {
        self.expect('[')?;
        let mut values = Vec::new();
        loop {
            self.skip();
            if self.eat(']') {
                return Ok(Bson::Array(values));
            }
            values.push(self.value()?);
            self.skip();
            if !self.eat(',') {
                self.expect(']')?;
                return Ok(Bson::Array(values));
            }
        }
    }

    fn string(&mut self) -> Result<String, ParseError> {
        let start = self.at;
        let Some(quote) = self.peek().filter(|c| matches!(c, '"' | '\'')) else {
            return Err(self.error("Expected text in quotes here"));
        };
        self.bump();
        let mut text = String::new();
        loop {
            let Some(character) = self.peek() else {
                return Err(ParseError {
                    message: "This text has no closing quote".into(),
                    at: start,
                });
            };
            self.bump();
            match character {
                c if c == quote => return Ok(text),
                '\\' => {
                    let Some(escaped) = self.peek() else { continue };
                    self.bump();
                    match escaped {
                        'n' => text.push('\n'),
                        't' => text.push('\t'),
                        'r' => text.push('\r'),
                        'b' => text.push('\u{8}'),
                        'f' => text.push('\u{c}'),
                        '0' => text.push('\0'),
                        'u' => {
                            let code = self.rest().get(..4).unwrap_or_default();
                            let decoded =
                                u32::from_str_radix(code, 16).ok().and_then(char::from_u32);
                            match decoded {
                                Some(decoded) if code.len() == 4 => {
                                    text.push(decoded);
                                    self.at += 4;
                                }
                                _ => return Err(self.error("Expected four hexadecimal digits")),
                            }
                        }
                        other => text.push(other),
                    }
                }
                '\n' => {
                    return Err(ParseError {
                        message: "This text has no closing quote".into(),
                        at: start,
                    });
                }
                other => text.push(other),
            }
        }
    }

    fn regex(&mut self) -> Result<Bson, ParseError> {
        let start = self.at;
        self.bump();
        let mut pattern = String::new();
        let mut in_class = false;
        loop {
            let Some(character) = self.peek() else {
                return Err(ParseError {
                    message: "This regular expression has no closing /".into(),
                    at: start,
                });
            };
            self.bump();
            match character {
                '/' if !in_class => break,
                '\\' => {
                    pattern.push('\\');
                    if let Some(next) = self.peek() {
                        pattern.push(next);
                        self.bump();
                    }
                    continue;
                }
                '[' => in_class = true,
                ']' => in_class = false,
                '\n' => {
                    return Err(ParseError {
                        message: "This regular expression has no closing /".into(),
                        at: start,
                    });
                }
                _ => {}
            }
            pattern.push(character);
        }
        let mut options = String::new();
        while let Some(flag) = self.peek().filter(char::is_ascii_alphabetic) {
            options.push(flag);
            self.bump();
        }
        Ok(regex(pattern, &options))
    }

    fn number(&mut self) -> Result<Bson, ParseError> {
        let start = self.at;
        if matches!(self.peek(), Some('-' | '+')) {
            self.bump();
        }
        let rest = self.rest();
        if let Some(word) = ["Infinity", "NaN"]
            .iter()
            .find(|word| rest.starts_with(**word))
        {
            self.at += word.len();
            let negative = self.text[start..].starts_with('-');
            let value = match (*word, negative) {
                ("NaN", _) => f64::NAN,
                (_, true) => f64::NEG_INFINITY,
                _ => f64::INFINITY,
            };
            return Ok(Bson::Double(value));
        }
        let mut whole = true;
        while let Some(character) = self.peek() {
            match character {
                '0'..='9' => {}
                '.' => whole = false,
                'e' | 'E' => {
                    whole = false;
                    self.bump();
                    if matches!(self.peek(), Some('-' | '+')) {
                        self.bump();
                    }
                    continue;
                }
                _ => break,
            }
            self.bump();
        }
        let text = &self.text[start..self.at];
        if whole && let Ok(value) = text.parse::<i64>() {
            // As the shell stores them: small whole numbers as 32-bit integers.
            return Ok(match i32::try_from(value) {
                Ok(small) => Bson::Int32(small),
                #[allow(clippy::cast_precision_loss)]
                Err(_) => Bson::Double(value as f64),
            });
        }
        text.parse::<f64>()
            .map(Bson::Double)
            .map_err(|_| ParseError {
                message: format!("“{text}” is not a number"),
                at: start,
            })
    }

    /// A word that stands for a value, or builds one: `true`, `ObjectId("…")`.
    fn named_value(&mut self, word: &str, at: usize) -> Result<Bson, ParseError> {
        match word {
            "true" => return Ok(Bson::Boolean(true)),
            "false" => return Ok(Bson::Boolean(false)),
            "null" | "undefined" => return Ok(Bson::Null),
            "Infinity" => return Ok(Bson::Double(f64::INFINITY)),
            "NaN" => return Ok(Bson::Double(f64::NAN)),
            "MinKey" | "MaxKey" => {
                self.skip();
                if self.peek() == Some('(') {
                    self.arguments()?;
                }
                return Ok(if word == "MinKey" {
                    Bson::MinKey
                } else {
                    Bson::MaxKey
                });
            }
            "new" => {
                self.skip();
                let at = self.at;
                let Some(name) = self.identifier() else {
                    return Err(self.error("Expected a type after new"));
                };
                return self.named_value(&name, at);
            }
            _ => {}
        }
        self.skip();
        if self.peek() != Some('(') {
            return Err(ParseError {
                message: format!("“{word}” is not a value Ops Manager knows"),
                at,
            });
        }
        let arguments = self.arguments()?;
        let fail = |message: &str| ParseError {
            message: format!("{word}: {message}"),
            at,
        };
        let first = arguments.first();
        match word {
            "ObjectId" => match first {
                None => Ok(Bson::ObjectId(ObjectId::new())),
                Some(Bson::String(hex)) => ObjectId::parse_str(hex)
                    .map(Bson::ObjectId)
                    .map_err(|_| fail("expected 24 hexadecimal digits")),
                Some(_) => Err(fail("expected text")),
            },
            "ISODate" | "Date" => match first {
                None => Ok(Bson::DateTime(DateTime::now())),
                Some(Bson::String(text)) => parse_date(text)
                    .map(Bson::DateTime)
                    .ok_or_else(|| fail("expected a date such as 2024-05-31T12:00:00Z")),
                Some(number) => as_i64(number)
                    .map(|millis| Bson::DateTime(DateTime::from_millis(millis)))
                    .ok_or_else(|| fail("expected text or milliseconds")),
            },
            "NumberLong" | "Long" => first
                .and_then(as_i64)
                .map(Bson::Int64)
                .ok_or_else(|| fail("expected a whole number")),
            "NumberInt" | "Int32" => first
                .and_then(as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .map(Bson::Int32)
                .ok_or_else(|| fail("expected a 32-bit whole number")),
            "NumberDecimal" | "Decimal128" => {
                let text = match first {
                    Some(Bson::String(text)) => text.clone(),
                    Some(Bson::Int32(value)) => value.to_string(),
                    Some(Bson::Double(value)) => value.to_string(),
                    _ => return Err(fail("expected a number in quotes")),
                };
                text.parse()
                    .map(Bson::Decimal128)
                    .map_err(|_| fail("not a decimal number"))
            }
            "UUID" => match first {
                Some(Bson::String(text)) => {
                    let hex: String = text.chars().filter(|c| *c != '-').collect();
                    let bytes = (hex.len() == 32)
                        .then(|| decode_hex(&hex))
                        .flatten()
                        .ok_or_else(|| fail("expected 32 hexadecimal digits"))?;
                    Ok(Bson::Binary(Binary {
                        subtype: BinarySubtype::Uuid,
                        bytes,
                    }))
                }
                _ => Err(fail("expected text")),
            },
            "BinData" => match (arguments.first().and_then(as_i64), arguments.get(1)) {
                (Some(subtype), Some(Bson::String(base64))) => {
                    let subtype = u8::try_from(subtype).map_err(|_| fail("bad subtype"))?;
                    Binary::from_base64(base64, BinarySubtype::from(subtype))
                        .map(Bson::Binary)
                        .map_err(|_| fail("expected base64"))
                }
                _ => Err(fail("expected a subtype and base64 text")),
            },
            "Timestamp" => {
                let (time, increment) = match (first, arguments.get(1)) {
                    (Some(Bson::Document(parts)), None) => (parts.get("t"), parts.get("i")),
                    (time, increment) => (time, increment),
                };
                let part = |value: Option<&Bson>| {
                    value
                        .and_then(as_i64)
                        .and_then(|value| u32::try_from(value).ok())
                };
                match (part(time), part(increment)) {
                    (Some(time), Some(increment)) => {
                        Ok(Bson::Timestamp(Timestamp { time, increment }))
                    }
                    _ => Err(fail("expected seconds and an increment")),
                }
            }
            "RegExp" => match (first, arguments.get(1)) {
                (Some(Bson::String(pattern)), options) => {
                    let options = match options {
                        Some(Bson::String(options)) => options.as_str(),
                        _ => "",
                    };
                    Ok(regex(pattern.clone(), options))
                }
                _ => Err(fail("expected a pattern in quotes")),
            },
            _ => Err(ParseError {
                message: format!("“{word}” is not a value Ops Manager knows"),
                at,
            }),
        }
    }
}

fn text_argument(arguments: &[Bson], at: usize, what: &str) -> Result<String, ParseError> {
    match arguments {
        [Bson::String(text)] if !text.is_empty() => Ok(text.clone()),
        _ => Err(ParseError {
            message: format!("Name {what} in quotes"),
            at,
        }),
    }
}

/// A whole number, however it was written.
pub fn as_i64(value: &Bson) -> Option<i64> {
    match value {
        Bson::Int32(value) => Some(i64::from(*value)),
        Bson::Int64(value) => Some(*value),
        #[allow(clippy::cast_possible_truncation)]
        Bson::Double(value) if value.fract() == 0.0 && value.abs() < 9.0e18 => Some(*value as i64),
        Bson::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// Options sorted, as the format wants them.
fn regex(pattern: String, options: &str) -> Bson {
    let mut options: Vec<char> = options.chars().collect();
    options.sort_unstable();
    options.dedup();
    Bson::RegularExpression(Regex {
        pattern,
        options: options.into_iter().collect(),
    })
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let value = chunk.iter().enumerate().fold(0u32, |value, (index, byte)| {
            value | u32::from(*byte) << (16 - 8 * index)
        });
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(char::from(
                    ALPHABET[(value >> (18 - 6 * index) & 63) as usize],
                ));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(hex.get(index..index + 2)?, 16).ok())
        .collect()
}

/// A date as the shell takes it: with or without a time, UTC unless told.
fn parse_date(text: &str) -> Option<DateTime> {
    let text = text.trim();
    let utc = jiff::tz::TimeZone::UTC;
    let millis = if let Ok(instant) = text.parse::<jiff::Timestamp>() {
        instant.as_millisecond()
    } else if let Ok(civil) = text.parse::<jiff::civil::DateTime>() {
        utc.to_timestamp(civil).ok()?.as_millisecond()
    } else {
        let day = text.parse::<jiff::civil::Date>().ok()?;
        utc.to_timestamp(day.to_datetime(jiff::civil::Time::midnight()))
            .ok()?
            .as_millisecond()
    };
    Some(DateTime::from_millis(millis))
}

/// Writes a value as one would type it in the shell, laid out on several
/// lines past `WIDTH` characters.
pub fn write(value: &Bson) -> String {
    let mut out = String::new();
    write_value(&mut out, value, 0);
    out
}

/// Under this many characters, a document stays on one line.
const WIDTH: usize = 80;

fn write_value(out: &mut String, value: &Bson, depth: usize) {
    match value {
        Bson::Document(document) => {
            let entries: Vec<(String, &Bson)> = document
                .iter()
                .map(|(key, value)| (write_key(key), value))
                .collect();
            write_list(out, '{', '}', &entries, depth);
        }
        Bson::Array(values) => {
            let entries: Vec<(String, &Bson)> =
                values.iter().map(|value| (String::new(), value)).collect();
            write_list(out, '[', ']', &entries, depth);
        }
        scalar => out.push_str(&write_scalar(scalar)),
    }
}

fn write_list(
    out: &mut String,
    open: char,
    close: char,
    entries: &[(String, &Bson)],
    depth: usize,
) {
    if entries.is_empty() {
        out.push(open);
        out.push(close);
        return;
    }
    let item = |(key, value): &(String, &Bson), depth: usize| {
        let mut text = String::new();
        if !key.is_empty() {
            let _ = write!(text, "{key}: ");
        }
        write_value(&mut text, value, depth);
        text
    };
    let flat: Vec<String> = entries.iter().map(|entry| item(entry, 0)).collect();
    let spaced = open == '{';
    let one_line = if spaced {
        format!("{open} {} {close}", flat.join(", "))
    } else {
        format!("{open}{}{close}", flat.join(", "))
    };
    if one_line.len() + depth * 2 <= WIDTH && !one_line.contains('\n') {
        out.push_str(&one_line);
        return;
    }
    out.push(open);
    let indent = "  ".repeat(depth + 1);
    for (index, entry) in entries.iter().enumerate() {
        out.push('\n');
        out.push_str(&indent);
        out.push_str(&item(entry, depth + 1));
        if index + 1 < entries.len() {
            out.push(',');
        }
    }
    out.push('\n');
    out.push_str(&"  ".repeat(depth));
    out.push(close);
}

fn write_key(key: &str) -> String {
    let plain = key
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '$');
    if plain { key.to_owned() } else { quote(key) }
}

fn quote(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| format!("\"{text}\""))
}

/// A value that is not a document nor an array, as the shell writes it.
pub fn write_scalar(value: &Bson) -> String {
    match value {
        Bson::String(text) => quote(text),
        Bson::Int32(number) => number.to_string(),
        Bson::Int64(number) => format!("NumberLong({number})"),
        Bson::Double(number) => write_double(*number),
        Bson::Boolean(value) => value.to_string(),
        Bson::Null | Bson::Undefined => "null".into(),
        Bson::ObjectId(id) => format!("ObjectId(\"{id}\")"),
        Bson::DateTime(date) => format!("ISODate(\"{}\")", write_date(*date)),
        Bson::Decimal128(number) => format!("NumberDecimal(\"{number}\")"),
        Bson::RegularExpression(regex) => format!("/{}/{}", regex.pattern, regex.options),
        Bson::Timestamp(stamp) => {
            format!("Timestamp({{ t: {}, i: {} }})", stamp.time, stamp.increment)
        }
        Bson::Binary(binary)
            if binary.subtype == BinarySubtype::Uuid && binary.bytes.len() == 16 =>
        {
            let hex: String = binary
                .bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            format!(
                "UUID(\"{}-{}-{}-{}-{}\")",
                &hex[..8],
                &hex[8..12],
                &hex[12..16],
                &hex[16..20],
                &hex[20..]
            )
        }
        Bson::Binary(binary) => {
            format!(
                "BinData({}, \"{}\")",
                u8::from(binary.subtype),
                base64(&binary.bytes)
            )
        }
        Bson::MinKey => "MinKey".into(),
        Bson::MaxKey => "MaxKey".into(),
        other => other.clone().into_relaxed_extjson().to_string(),
    }
}

pub fn write_double(number: f64) -> String {
    if number.is_nan() {
        "NaN".into()
    } else if number.is_infinite() {
        if number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .into()
    } else {
        // Rust writes 3.0 as "3", as JavaScript does.
        number.to_string()
    }
}

pub fn write_date(date: DateTime) -> String {
    date.try_to_rfc3339_string()
        .unwrap_or_else(|_| date.timestamp_millis().to_string())
}

#[cfg(test)]
mod tests {
    use mongodb::bson::doc;

    use super::*;

    fn call(text: &str) -> Call {
        match parse(text).unwrap().remove(0) {
            Statement::Call(call) => call,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn reads_what_the_shell_takes() {
        let found = call(
            "db.books.find({ year: { $gte: 2000 }, 'title': /^the/i }, { _id: 0 })\n  .sort({ year: -1 }).limit(5)",
        );
        assert_eq!(found.collection.as_deref(), Some("books"));
        assert_eq!(found.method.name, "find");
        assert_eq!(found.method.at, 9);
        assert_eq!(
            found.method.arguments,
            [
                Bson::Document(
                    doc! { "year": { "$gte": 2000 }, "title": regex("^the".into(), "i") }
                ),
                Bson::Document(doc! { "_id": 0 }),
            ]
        );
        let names: Vec<_> = found.modifiers.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["sort", "limit"]);

        let other =
            call(r#"db.getSiblingDB("shop").getCollection("order items").countDocuments()"#);
        assert_eq!(other.database.as_deref(), Some("shop"));
        assert_eq!(other.collection.as_deref(), Some("order items"));
        assert_eq!(
            call("db.system.users.find()").collection.as_deref(),
            Some("system.users")
        );
        assert_eq!(call("db['a-b'].find()").collection.as_deref(), Some("a-b"));
        assert_eq!(call("db.runCommand({ ping: 1 })").collection, None);
    }

    #[test]
    fn splits_statements_on_semicolons_and_lines() {
        let statements =
            parse("use shop\nshow collections;\n// a comment\ndb.a.find()\ndb.b.find() ; ")
                .unwrap();
        assert_eq!(statements.len(), 4);
        assert_eq!(
            statements[0],
            Statement::Use {
                database: "shop".into(),
                at: 0
            }
        );
        assert!(matches!(
            statements[1],
            Statement::Show {
                what: Show::Collections,
                ..
            }
        ));
    }

    #[test]
    fn reads_shell_values() {
        let value = parse_value(
            r#"{ id: ObjectId("65a1b2c3d4e5f60718293a4b"), at: ISODate("2024-05-31"),
                 n: NumberLong("9007199254740993"), d: NumberDecimal("1.10"), big: 3000000000,
                 f: -1.5e3, u: UUID("123e4567-e89b-12d3-a456-426614174000"), x: null, list: [1, 'a',], }"#,
        )
        .unwrap();
        let Bson::Document(found) = value else {
            panic!()
        };
        assert_eq!(
            found.get_object_id("id").unwrap().to_hex(),
            "65a1b2c3d4e5f60718293a4b"
        );
        assert_eq!(
            write_date(*found.get_datetime("at").unwrap()),
            "2024-05-31T00:00:00Z"
        );
        assert_eq!(found.get_i64("n").unwrap(), 9_007_199_254_740_993);
        assert_eq!(found.get_f64("big").unwrap(), 3_000_000_000.0);
        assert_eq!(found.get_f64("f").unwrap(), -1500.0);
        assert!(matches!(found.get("u"), Some(Bson::Binary(b)) if b.bytes.len() == 16));
        assert_eq!(found.get_array("list").unwrap().len(), 2);
    }

    #[test]
    fn says_where_it_stopped() {
        let error = parse("db.books.find({ year: }").unwrap_err();
        assert_eq!(error.at, 22);
        let error = parse("db.books").unwrap_err();
        assert_eq!(error.message, "Add a method, such as .find()");
        let error = parse("select * from books").unwrap_err();
        assert_eq!(error.at, 0);
        let error = parse("db.books.find({ a: Foo(1) })").unwrap_err();
        assert!(error.message.contains("Foo"), "{error:?}");
        assert_eq!(error.at, 19);
    }

    #[test]
    fn writes_values_back() {
        let value = Bson::Document(doc! {
            "_id": ObjectId::parse_str("65a1b2c3d4e5f60718293a4b").unwrap(),
            "a b": "Ada",
            "n": 3_i64,
        });
        let text = write(&value);
        assert_eq!(
            text,
            r#"{ _id: ObjectId("65a1b2c3d4e5f60718293a4b"), "a b": "Ada", n: NumberLong(3) }"#
        );
        assert_eq!(parse_value(&text).unwrap(), value);
        let long = Bson::Array((0..30).map(Bson::Int32).collect());
        assert!(write(&long).contains('\n'));
    }
}
