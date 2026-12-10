// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! JSON as the C# provider reads and writes it with System.Text.Json.
//!
//! Reading is `JsonDocument`'s: strict RFC 8259 text, at most 64 levels deep, and the last of two properties with
//! one name wins. Text is decoded only when it's read, so a broken escape fails the value that holds it, not the
//! document. The accessors throw where `JsonElement`'s do, as [`Unreadable`].
//!
//! Writing is `JsonNode.ToJsonString()`'s: properties in the order they were set, numbers copied from Google exactly
//! as it wrote them, and text escaped as .NET's default encoder does it.

use std::fmt;

/// `JsonDocument`'s depth limit: deeper text isn't JSON to C#.
const MAX_DEPTH: usize = 64;

/// Text that isn't JSON (C#'s `JsonException`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotJson(pub(crate) String);

impl fmt::Display for NotJson {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the text isn't JSON: {}", self.0)
    }
}

/// A value that isn't what reading it needs, or doesn't hold a valid date, number or text (C#'s
/// `InvalidOperationException` and `FormatException`, which an event sync skips past).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unreadable(pub(crate) String);

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A value read from JSON text, which it borrows.
#[derive(Debug, Clone)]
pub(crate) struct Value<'a> {
    /// The value's own text, as `JsonElement.GetRawText()` gives it.
    pub(crate) raw: &'a str,
    pub(crate) kind: Kind<'a>,
}

#[derive(Debug, Clone)]
pub(crate) enum Kind<'a> {
    Null,
    True,
    False,
    Number,
    String,
    Array(Vec<Value<'a>>),
    /// Properties in order.
    Object(Vec<(Name<'a>, Value<'a>)>),
}

/// A property's name.
#[derive(Debug, Clone)]
pub(crate) struct Name<'a> {
    /// As written, without its quotes.
    pub(crate) raw: &'a str,
    /// Decoded, or `None` when an escape in it leaves half of a UTF-16 pair.
    pub(crate) text: Option<String>,
}

impl<'a> Value<'a> {
    fn kind_name(&self) -> &'static str {
        match self.kind {
            Kind::Null => "Null",
            Kind::True => "True",
            Kind::False => "False",
            Kind::Number => "Number",
            Kind::String => "String",
            Kind::Array(_) => "Array",
            Kind::Object(_) => "Object",
        }
    }

    fn wrong_kind(&self, wanted: &str) -> Unreadable {
        Unreadable(format!(
            "The requested operation requires an element of type '{wanted}', but the target element has type '{}'.",
            self.kind_name()
        ))
    }

    pub(crate) fn is_object(&self) -> bool {
        matches!(self.kind, Kind::Object(_))
    }

    pub(crate) fn is_array(&self) -> bool {
        matches!(self.kind, Kind::Array(_))
    }

    pub(crate) fn is_string(&self) -> bool {
        matches!(self.kind, Kind::String)
    }

    /// `TryGetProperty`: the last property with the name, `None` without one, and an error when this isn't an
    /// object.
    ///
    /// Like `JsonDocument.TryGetNamedPropertyValue`, it looks from the last property back, and decodes a name with
    /// escapes only where it could be the one asked for: longer as written, with the name asked for longer than the
    /// text before its first escape, and that text the same. A broken escape is an error there, and skipped anywhere
    /// else.
    pub(crate) fn get(&self, name: &str) -> Result<Option<&Value<'a>>, Unreadable> {
        let Kind::Object(properties) = &self.kind else {
            return Err(self.wrong_kind("Object"));
        };
        for (key, value) in properties.iter().rev() {
            let Some(first) = key.raw.find('\\') else {
                if key.raw == name {
                    return Ok(Some(value));
                }
                continue;
            };
            if key.raw.len() > name.len()
                && name.len() > first
                && key.raw.as_bytes()[..first] == name.as_bytes()[..first]
            {
                match &key.text {
                    Some(text) if text == name => return Ok(Some(value)),
                    Some(_) => {}
                    None => return Err(broken_text()),
                }
            }
        }
        Ok(None)
    }

    /// The C# mappers' `Str`: a property's text when it's text, `None` when it's missing or something else.
    pub(crate) fn str(&self, name: &str) -> Result<Option<String>, Unreadable> {
        match self.get(name)? {
            Some(value) if value.is_string() => value.text().map(Some),
            _ => Ok(None),
        }
    }

    /// The C# mappers' `Bool`: whether a property is `true` itself.
    pub(crate) fn flag(&self, name: &str) -> Result<bool, Unreadable> {
        Ok(matches!(
            self.get(name)?,
            Some(Value {
                kind: Kind::True,
                ..
            })
        ))
    }

    /// `GetString()`: the text of a string, `None` for null, and an error for anything else or broken escapes.
    pub(crate) fn string(&self) -> Result<Option<String>, Unreadable> {
        match self.kind {
            Kind::Null => Ok(None),
            Kind::String => self.text().map(Some),
            _ => Err(self.wrong_kind("String")),
        }
    }

    fn text(&self) -> Result<String, Unreadable> {
        decode(&self.raw[1..self.raw.len() - 1]).ok_or_else(broken_text)
    }

    /// `EnumerateArray()`.
    pub(crate) fn items(&self) -> Result<&[Value<'a>], Unreadable> {
        match &self.kind {
            Kind::Array(items) => Ok(items),
            _ => Err(self.wrong_kind("Array")),
        }
    }

    /// `GetInt32()`: a number written as a whole number that fits 32 bits.
    pub(crate) fn int32(&self) -> Result<i32, Unreadable> {
        match self.kind {
            Kind::Number => self.raw.parse().map_err(|_| {
                Unreadable("One of the identified items was in an invalid format.".to_owned())
            }),
            _ => Err(self.wrong_kind("Number")),
        }
    }
}

fn broken_text() -> Unreadable {
    Unreadable("Cannot read invalid UTF-16 JSON text as string.".to_owned())
}

/// Reads JSON text as `JsonDocument.Parse` does.
pub(crate) fn parse(text: &str) -> Result<Value<'_>, NotJson> {
    let mut reader = Reader { text, at: 0 };
    reader.space();
    if reader.at == text.len() {
        return Err(NotJson("there's no value".to_owned()));
    }
    let value = reader.value(1)?;
    reader.space();
    if reader.at < text.len() {
        return Err(reader.fail("text after the value"));
    }
    Ok(value)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn fail(&self, what: &str) -> NotJson {
        NotJson(format!("{what} at byte {}", self.at))
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value<'a>, NotJson> {
        let start = self.at;
        let kind = match self.peek() {
            Some(b'{') => self.object(depth)?,
            Some(b'[') => self.array(depth)?,
            Some(b'"') => {
                self.string()?;
                Kind::String
            }
            Some(b'-' | b'0'..=b'9') => {
                self.number()?;
                Kind::Number
            }
            _ => self.literal()?,
        };
        Ok(Value {
            raw: &self.text[start..self.at],
            kind,
        })
    }

    fn literal(&mut self) -> Result<Kind<'a>, NotJson> {
        for (word, kind) in [
            ("true", Kind::True),
            ("false", Kind::False),
            ("null", Kind::Null),
        ] {
            if self.text[self.at..].starts_with(word) {
                self.at += word.len();
                return Ok(kind);
            }
        }
        Err(self.fail("an invalid start of a value"))
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Result<(), NotJson> {
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        match self.peek() {
            Some(b'0') => self.at += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err(self.fail("a number without digits")),
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            if self.digits() == 0 {
                return Err(self.fail("a number without decimals after its point"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if self.digits() == 0 {
                return Err(self.fail("a number without an exponent"));
            }
        }
        Ok(())
    }

    /// Checks a string's text and escapes; decoding waits until it's read.
    fn string(&mut self) -> Result<(), NotJson> {
        self.at += 1;
        loop {
            match self.peek() {
                None => return Err(self.fail("text without its closing quote")),
                Some(b'"') => {
                    self.at += 1;
                    return Ok(());
                }
                Some(b'\\') => {
                    self.at += 1;
                    match self.peek() {
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                            self.at += 1
                        }
                        Some(b'u') => {
                            let hex = self.text.get(self.at + 1..self.at + 5);
                            if !hex.is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit())) {
                                return Err(self.fail("an escape without four hex digits"));
                            }
                            self.at += 5;
                        }
                        _ => return Err(self.fail("an unknown escape")),
                    }
                }
                Some(byte) if byte < 0x20 => return Err(self.fail("a control character in text")),
                Some(_) => self.at += 1,
            }
        }
    }

    fn nested(&mut self, depth: usize) -> Result<(), NotJson> {
        if depth > MAX_DEPTH {
            return Err(self.fail("text nested deeper than 64 levels"));
        }
        self.at += 1;
        self.space();
        Ok(())
    }

    fn array(&mut self, depth: usize) -> Result<Kind<'a>, NotJson> {
        self.nested(depth)?;
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Kind::Array(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.space();
            match self.peek() {
                Some(b',') => {
                    self.at += 1;
                    self.space();
                }
                Some(b']') => {
                    self.at += 1;
                    return Ok(Kind::Array(items));
                }
                _ => return Err(self.fail("a list without its comma or closing bracket")),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Kind<'a>, NotJson> {
        self.nested(depth)?;
        let mut properties = Vec::new();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Kind::Object(properties));
        }
        loop {
            if self.peek() != Some(b'"') {
                return Err(self.fail("a property without its quoted name"));
            }
            let start = self.at;
            self.string()?;
            let raw = &self.text[start + 1..self.at - 1];
            let name = Name {
                raw,
                text: decode(raw),
            };
            self.space();
            if self.peek() != Some(b':') {
                return Err(self.fail("a property without its colon"));
            }
            self.at += 1;
            self.space();
            properties.push((name, self.value(depth + 1)?));
            self.space();
            match self.peek() {
                Some(b',') => {
                    self.at += 1;
                    self.space();
                }
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Kind::Object(properties));
                }
                _ => return Err(self.fail("an object without its comma or closing brace")),
            }
        }
    }
}

/// The text of a string's checked contents, or `None` when an escape leaves half of a UTF-16 pair.
fn decode(inner: &str) -> Option<String> {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    let mut units = Vec::new();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                units.clear();
                units.push(u16::from_str_radix(&hex, 16).ok()?);
                // A high surrogate needs its low half in the next escape.
                if (0xD800..0xDC00).contains(&units[0]) {
                    let rest = chars.as_str();
                    let low = rest
                        .strip_prefix("\\u")
                        .and_then(|r| r.get(..4))
                        .and_then(|h| u16::from_str_radix(h, 16).ok())
                        .filter(|low| (0xDC00..0xE000).contains(low))?;
                    units.push(low);
                    chars = rest[6..].chars();
                }
                out.push(char::decode_utf16(units.iter().copied()).next()?.ok()?);
            }
            other => out.push(other),
        }
    }
    Some(out)
}

/// A value being written: the body of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Node {
    Null,
    Bool(bool),
    /// A number, written exactly as given.
    Number(String),
    Text(String),
    Array(Vec<Node>),
    Object(Object),
    /// A part copied from Google that C# couldn't copy either (a broken escape, a name twice). C# copies lazily and
    /// fails only on a part it changes or sends, so this fails only if it's still there when the body is sent
    /// ([`Object::check`]).
    Invalid(Unreadable),
}

impl From<&str> for Node {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Node {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<bool> for Node {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i32> for Node {
    fn from(value: i32) -> Self {
        Self::Number(value.to_string())
    }
}

impl From<Object> for Node {
    fn from(value: Object) -> Self {
        Self::Object(value)
    }
}

impl From<Option<&str>> for Node {
    fn from(text: Option<&str>) -> Self {
        text.map_or(Self::Null, Node::from)
    }
}

/// A `JsonObject`: properties in the order they were first set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Object(Vec<(String, Node)>);

impl Object {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Sets a property; one that's already there keeps its place.
    pub(crate) fn set(&mut self, name: &str, value: impl Into<Node>) {
        let value = value.into();
        match self.0.iter_mut().find(|(key, _)| key == name) {
            Some((_, old)) => *old = value,
            None => self.0.push((name.to_owned(), value)),
        }
    }

    /// Builds an object from properties in order.
    pub(crate) fn with<const N: usize>(properties: [(&str, Node); N]) -> Self {
        let mut object = Self::new();
        for (name, value) in properties {
            object.set(name, value);
        }
        object
    }

    pub(crate) fn remove(&mut self, name: &str) {
        self.0.retain(|(key, _)| key != name);
    }

    /// `ToJsonString()`.
    ///
    /// A part copied from Google that can't be sent is an error here, wherever the body was built.
    pub(crate) fn to_json(&self) -> Result<String, Unreadable> {
        self.check()?;
        let mut out = String::new();
        write_object(self, &mut out);
        Ok(out)
    }
}

/// `JsonNode.Parse(value.GetRawText())`: a copy of a value read from Google, to send back.
///
/// A part C# can't copy (a broken escape; an object with a name twice) becomes [`Node::Invalid`]: C# throws on such an
/// object when it changes it, and sends one it leaves alone back as it came, twice over, which is refused here (the
/// 2026-12-09 decision allows it).
pub(crate) fn copy(value: &Value<'_>) -> Node {
    match &value.kind {
        Kind::Null => Node::Null,
        Kind::True => Node::Bool(true),
        Kind::False => Node::Bool(false),
        Kind::Number => Node::Number(value.raw.to_owned()),
        Kind::String => value.text().map_or_else(Node::Invalid, Node::Text),
        Kind::Array(items) => Node::Array(items.iter().map(copy).collect()),
        Kind::Object(properties) => {
            let mut object = Object::new();
            for (name, item) in properties {
                let Some(name) = name.text.as_deref() else {
                    return Node::Invalid(broken_text());
                };
                if object.0.iter().any(|(known, _)| known == name) {
                    return Node::Invalid(Unreadable(format!(
                        "An item with the same key has already been added. Key: {name}"
                    )));
                }
                object.set(name, copy(item));
            }
            Node::Object(object)
        }
    }
}

/// A copy of an object read from Google, to change; an error for anything else, as C#'s cast to `JsonObject` throws,
/// or for one C# can't change.
pub(crate) fn copy_object(value: &Value<'_>) -> Result<Object, Unreadable> {
    match copy(value) {
        Node::Object(object) => Ok(object),
        Node::Invalid(error) => Err(error),
        _ => Err(Unreadable(
            "Unable to cast the value to an object.".to_owned(),
        )),
    }
}

impl Object {
    /// The first part copied from Google that can't be sent, if one is still there.
    pub(crate) fn check(&self) -> Result<(), Unreadable> {
        fn node(n: &Node) -> Result<(), Unreadable> {
            match n {
                Node::Invalid(error) => Err(error.clone()),
                Node::Array(items) => items.iter().try_for_each(node),
                Node::Object(object) => object.check(),
                _ => Ok(()),
            }
        }
        self.0.iter().try_for_each(|(_, value)| node(value))
    }
}

fn write_object(object: &Object, out: &mut String) {
    out.push('{');
    for (i, (name, value)) in object.0.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_text(name, out);
        out.push(':');
        write_node(value, out);
    }
    out.push('}');
}

fn write_node(node: &Node, out: &mut String) {
    match node {
        // `to_json` checks the body before it's written.
        Node::Invalid(_) => unreachable!("a body is checked before it's written"),
        Node::Null => out.push_str("null"),
        Node::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Node::Number(raw) => out.push_str(raw),
        Node::Text(text) => write_text(text, out),
        Node::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_node(item, out);
            }
            out.push(']');
        }
        Node::Object(object) => write_object(object, out),
    }
}

/// Text as .NET's default JavaScript encoder writes it: printable ASCII as it is except the characters HTML gives
/// meaning to, short escapes for the common controls, and `\uXXXX` (upper-case) for everything else, a character
/// outside the Basic Multilingual Plane as its UTF-16 pair.
fn write_text(text: &str, out: &mut String) {
    use std::fmt::Write;

    out.push('"');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' '..='~' if !matches!(c, '"' | '&' | '\'' | '+' | '<' | '>' | '`') => out.push(c),
            _ => {
                let mut units = [0; 2];
                for unit in c.encode_utf16(&mut units) {
                    // Writing to a String can't fail.
                    let _ = write!(out, "\\u{unit:04X}");
                }
            }
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_json_as_json_document_reads_it() {
        for (text, ok) in [
            ("{}", true),
            (" [1, -0, 1.5e+3, true, null, \"a\\u00e9\"] ", true),
            ("{\"a\":1,}", false),
            ("[01]", false),
            ("[1.]", false),
            ("{\"a\":1} x", false),
            ("// x\n{}", false),
            ("[\"\t\"]", false),
            ("[\"\\x\"]", false),
            ("", false),
            ("nul", false),
        ] {
            assert_eq!(parse(text).is_ok(), ok, "{text:?}");
        }
    }

    #[test]
    fn broken_escapes_fail_only_when_read() {
        let value = parse(r#"{"a":"\ud800","b":"\ud83c\udf89","c":"\udc00x"}"#).unwrap();
        assert!(value.str("a").is_err());
        assert_eq!(value.str("b").unwrap().as_deref(), Some("\u{1f389}"));
        assert!(value.str("c").is_err());
    }

    #[test]
    fn the_last_of_two_properties_wins() {
        let value = parse(r#"{"id":"first","id":"second"}"#).unwrap();
        assert_eq!(value.str("id").unwrap().as_deref(), Some("second"));
    }

    #[test]
    fn whole_numbers_that_fit_32_bits() {
        let read = |text: &str| parse(text).unwrap().int32();
        assert_eq!(read("-0"), Ok(0));
        assert_eq!(read("2147483647"), Ok(i32::MAX));
        assert!(read("2147483648").is_err());
        assert!(read("10.0").is_err());
        assert!(read("1e1").is_err());
        assert!(read("\"10\"").is_err());
    }

    #[test]
    fn escapes_as_dotnet_writes_them() {
        let mut out = String::new();
        write_text("a\"<>&'+`\\/\u{7f}\u{1}\u{e9}\u{1f389}\n", &mut out);
        assert_eq!(
            out,
            r#""a\u0022\u003C\u003E\u0026\u0027\u002B\u0060\\/\u007F\u0001\u00E9\uD83C\uDF89\n""#
        );
    }
}
