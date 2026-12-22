//! Property names shared by ECMAScript class fields and TypeScript members.

use std::collections::HashMap;

use crate::error::{FieldLoweringError, SigilStitchError};
use crate::lang::CodeLang;
use crate::spec::field_spec::FieldSequenceIntent;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Syntax {
    JavaScript,
    TypeScript,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) enum MemberKey {
    Instance(Vec<u16>),
    Static(Vec<u16>),
    Private(Vec<u16>),
}

impl Syntax {
    pub(crate) fn member_key(self, name: &str, is_static: bool) -> Option<MemberKey> {
        let key = if let Some(key) = text_key(name) {
            key
        } else {
            self.numeric_key(name)?.encode_utf16().collect()
        };
        Some(if name.starts_with('#') {
            // Static and instance private names share one class-wide namespace.
            MemberKey::Private(key)
        } else if is_static {
            MemberKey::Static(key)
        } else {
            MemberKey::Instance(key)
        })
    }

    fn accepts_number(self, name: &str) -> bool {
        // TS1539: BigInt is not a TypeScript property-name literal.
        (self == Self::JavaScript || !name.ends_with('n')) && is_numeric_literal(name)
    }

    pub(crate) fn is_valid_property_name(self, name: &str) -> bool {
        text_key(name).is_some() || self.accepts_number(name)
    }
}

pub(super) fn collect_key_collisions(
    lang: &dyn CodeLang,
    syntax: Syntax,
    fields: FieldSequenceIntent<'_>,
    errors: &mut Vec<SigilStitchError>,
) {
    if fields.fields().len() < 2 {
        return;
    }
    let mut keys = HashMap::new();
    for field in fields.fields() {
        let Some(key) = syntax.member_key(field.name(), field.modifiers().is_static) else {
            continue;
        };
        let first = *keys.entry(key).or_insert(field.name());
        if first != field.name() {
            errors.push(
                FieldLoweringError::InvalidField {
                    language: lang.file_extension().to_string(),
                    field_name: field.name().to_string(),
                    context: fields.context(),
                    reason: format!("field name denotes the same property key as {first:?}"),
                }
                .into(),
            );
        }
    }
}

fn is_identifier_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch == '$' || unicode_id_start::is_id_start(ch))
        && chars.all(|ch| {
            ch == '$'
                || ch == '\u{200c}'
                || ch == '\u{200d}'
                || unicode_id_start::is_id_continue(ch)
        })
}

// ECMAScript keys are sequences of UTF-16 code units. Escaped surrogate
// pairs must match literal supplementary characters, but lone surrogates
// are legal and must not be replaced by U+FFFD.
fn decode_string_literal(name: &str) -> Option<Vec<u16>> {
    let quote = name.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let body = name.strip_prefix(quote)?.strip_suffix(quote)?;
    let mut chars = body.chars().peekable();
    let mut decoded = Vec::new();
    while let Some(ch) = chars.next() {
        if ch == quote || matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            return None;
        }
        let scalar = if ch == '\\' {
            match chars.next()? {
                '\n' | '\u{2028}' | '\u{2029}' => continue,
                '\r' => {
                    chars.next_if_eq(&'\n');
                    continue;
                }
                'b' => '\u{0008}',
                'f' => '\u{000c}',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'v' => '\u{000b}',
                '0' if !chars.peek().is_some_and(char::is_ascii_digit) => '\0',
                'u' if chars.next_if_eq(&'{').is_some() => {
                    let mut value = chars.next()?.to_digit(16)?;
                    while let Some(c) = chars.next_if(char::is_ascii_hexdigit) {
                        value = value * 16 + c.to_digit(16)?;
                        if value > 0x10ffff {
                            return None;
                        }
                    }
                    chars.next_if_eq(&'}')?;
                    if let Ok(unit) = u16::try_from(value) {
                        decoded.push(unit);
                        continue;
                    }
                    char::from_u32(value)?
                }
                escape @ ('x' | 'u') => {
                    let count = if escape == 'x' { 2 } else { 4 };
                    let mut value = 0;
                    for _ in 0..count {
                        value = value * 16 + chars.next()?.to_digit(16)? as u16;
                    }
                    decoded.push(value);
                    continue;
                }
                '0'..='9' => return None,
                other => other,
            }
        } else {
            ch
        };
        decoded.extend_from_slice(scalar.encode_utf16(&mut [0; 2]));
    }
    Some(decoded)
}

fn digits_with_separators(value: &str, is_digit: fn(char) -> bool) -> bool {
    !value.is_empty()
        && !value.starts_with('_')
        && !value.ends_with('_')
        && !value.contains("__")
        && value.chars().all(|ch| ch == '_' || is_digit(ch))
}

fn is_numeric_literal(name: &str) -> bool {
    let (value, bigint) = name
        .strip_suffix('n')
        .map_or((name, false), |value| (value, true));
    if let Some(digits) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        return digits_with_separators(digits, |ch| ch.is_ascii_hexdigit());
    }
    if let Some(digits) = value
        .strip_prefix("0o")
        .or_else(|| value.strip_prefix("0O"))
    {
        return digits_with_separators(digits, |ch| matches!(ch, '0'..='7'));
    }
    if let Some(digits) = value
        .strip_prefix("0b")
        .or_else(|| value.strip_prefix("0B"))
    {
        return digits_with_separators(digits, |ch| matches!(ch, '0' | '1'));
    }
    if bigint {
        let valid = digits_with_separators(value, |ch| ch.is_ascii_digit());
        let digits = value.replace('_', "");
        return valid && (digits == "0" || !digits.starts_with('0'));
    }
    if value.starts_with(['+', '-'])
        || !value.chars().any(|ch| ch.is_ascii_digit())
        || value
            .chars()
            .any(|ch| !ch.is_ascii_digit() && !matches!(ch, '_' | '.' | 'e' | 'E' | '+' | '-'))
        || value
            .char_indices()
            .filter(|(_, ch)| *ch == '_')
            .any(|(index, _)| {
                !value[..index]
                    .chars()
                    .next_back()
                    .is_some_and(|ch| ch.is_ascii_digit())
                    || !value[index + 1..]
                        .chars()
                        .next()
                        .is_some_and(|ch| ch.is_ascii_digit())
            })
    {
        return false;
    }
    let normalized = value.replace('_', "");
    if normalized.starts_with('0') && normalized.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
        return false;
    }
    normalized.parse::<f64>().is_ok()
}

// Non-decimal literals can exceed native integer widths. Convert before
// rounding so BigInt keys stay exact and Number keys round only once.
fn decimal_digits(digits: &str, radix: u32) -> String {
    let mut decimal = vec![0];
    for ch in digits.chars() {
        let mut carry = ch.to_digit(radix).expect("validated radix digit");
        for digit in &mut decimal {
            carry += *digit * radix;
            *digit = carry % 10;
            carry /= 10;
        }
        while carry != 0 {
            decimal.push(carry % 10);
            carry /= 10;
        }
    }
    decimal
        .into_iter()
        .rev()
        .map(|n| char::from(b'0' + n as u8))
        .collect()
}

impl Syntax {
    fn numeric_key(self, name: &str) -> Option<String> {
        if !self.accepts_number(name) {
            return None;
        }
        let mut decimal = name.trim_end_matches('n').replace('_', "");
        let bits_per_digit = match decimal.as_bytes() {
            [b'0', b'x' | b'X', ..] => 4,
            [b'0', b'o' | b'O', ..] => 3,
            [b'0', b'b' | b'B', ..] => 1,
            _ => 0,
        };
        if bits_per_digit > 0 {
            let digits = decimal[2..].trim_start_matches('0');
            // A Number with more than 1024 significant bits necessarily
            // overflows. Keep the conversion bounded even for huge literals.
            if !name.ends_with('n') && digits.len() > 1024_usize.div_ceil(bits_per_digit) {
                return Some("Infinity".into());
            }
            decimal = decimal_digits(digits, 1 << bits_per_digit);
        }
        if name.ends_with('n') {
            return Some(decimal);
        }
        let number = decimal.parse::<f64>().ok()?;
        // Includes ECMAScript's shortest-decimal tie-breaking and exponent cutoffs.
        Some(ryu_js::Buffer::new().format(number).to_string())
    }
}

// Only textual names can denote `constructor` or `prototype`. Do not
// convert arbitrary-precision numeric keys unless comparing members.
pub(crate) fn text_key(name: &str) -> Option<Vec<u16>> {
    if let Some(private) = name.strip_prefix('#') {
        return is_identifier_name(private).then(|| private.encode_utf16().collect());
    }
    if name.starts_with(['\'', '"']) {
        return decode_string_literal(name);
    }
    is_identifier_name(name).then(|| name.encode_utf16().collect())
}

// Multiline literals would pick up indentation when emitted through %L.
// Remove only continuations, preserving escaped backslashes. Make NUL
// fixed-width so joining the lines cannot accidentally create an octal escape.
pub(crate) fn property_spelling(name: &str) -> String {
    // The spelling hook is callable before validation. Only a valid quoted
    // literal has line continuations; never join an invalid bare identifier.
    if !name.contains(['\n', '\r']) || decode_string_literal(name).is_none() {
        return name.to_string();
    }
    let mut output = String::with_capacity(name.len());
    let mut chars = name.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            output.push(ch);
            continue;
        }
        match chars.next() {
            Some('\n') => {}
            Some('\r') => {
                chars.next_if_eq(&'\n');
            }
            Some('0') => output.push_str("\\x00"),
            escaped => {
                output.push('\\');
                output.extend(escaped);
            }
        }
    }
    output
}

pub(crate) fn has_key(key: &Option<Vec<u16>>, expected: &str) -> bool {
    key.as_ref()
        .is_some_and(|units| units.iter().copied().eq(expected.encode_utf16()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_property_names_decode_every_supported_escape_form() {
        for (name, expected) in [
            (r#""""#, ""),
            ("'plain'", "plain"),
            (r#""\"\\""#, "\"\\"),
            (r#""\b\f\n\r\t\v\0""#, "\u{0008}\u{000c}\n\r\t\u{000b}\0"),
            (r#""\x41\u0042\u{43}""#, "ABC"),
            ("\"a\\\nb\"", "ab"),
            ("\"a\\\r\nb\"", "ab"),
            ("\"a\\\u{2028}b\"", "ab"),
            ("\"a\\\u{2029}b\"", "ab"),
            (r#""\u{10ffff}""#, "\u{10ffff}"),
        ] {
            assert_eq!(
                decode_string_literal(name),
                Some(expected.encode_utf16().collect()),
                "{name:?}"
            );
        }
    }

    #[test]
    fn malformed_string_property_names_fail_closed() {
        for name in [
            "",
            "\"",
            "\"unterminated",
            "'mismatch\"",
            "\"line\nfeed\"",
            "\"line\rfeed\"",
            "\"line\u{2028}feed\"",
            "\"line\u{2029}feed\"",
            r#""\""#,
            r#""\1""#,
            r#""\01""#,
            r#""\x""#,
            r#""\xGG""#,
            r#""\u123""#,
            r#""\u{}""#,
            r#""\u{110000}""#,
            r#""\u{1234567}""#,
            r#""\u{1234""#,
        ] {
            assert_eq!(decode_string_literal(name), None, "{name:?}");
        }
    }

    #[test]
    fn numeric_property_names_cover_radices_separators_bigints_and_exponents() {
        for (name, expected) in [
            ("0", "0"),
            ("123", "123"),
            ("1_000", "1000"),
            ("0xFF", "255"),
            ("0Xf_f", "255"),
            ("0o70", "56"),
            ("0O7_0", "56"),
            ("0b10", "2"),
            ("0B1_0", "2"),
            ("0n", "0"),
            ("12n", "12"),
            ("1_000n", "1000"),
            (".5", "0.5"),
            ("1.", "1"),
            ("1.5", "1.5"),
            ("1e2", "100"),
            ("1E+2", "100"),
            ("1e-2", "0.01"),
        ] {
            assert!(is_numeric_literal(name), "{name:?}");
            assert_eq!(
                Syntax::JavaScript.numeric_key(name).as_deref(),
                Some(expected),
                "{name:?}"
            );
        }

        for name in [
            "0x", "0x_FF", "0xFF_", "0xF__F", "0xGG", "0o8", "0b2", "01n", "01", "+1", "-1", ".",
            "1a", "1_", "1__0", "1_e2", "1e_2", "1..0", "1e",
        ] {
            assert!(!is_numeric_literal(name), "{name:?}");
            assert_eq!(Syntax::JavaScript.member_key(name, false), None, "{name:?}");
        }
        assert!(!is_numeric_literal("_1"));
        assert!(has_key(&text_key("_1"), "_1"));
    }

    #[test]
    fn property_keys_distinguish_identifiers_private_names_and_literals() {
        for (name, expected) in [
            ("field", "field"),
            ("$field", "$field"),
            ("a\u{200d}b", "a\u{200d}b"),
            ("#private", "private"),
            (r#""field-name""#, "field-name"),
            (r#""\x66ield""#, "field"),
        ] {
            assert!(has_key(&text_key(name), expected), "{name:?}");
        }
        for name in ["#", "#bad name", "bad name"] {
            assert_eq!(Syntax::JavaScript.member_key(name, false), None, "{name:?}");
        }
    }
}
