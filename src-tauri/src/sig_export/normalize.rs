//! Value clean-up, and the comparison keys SIG uses to recognise an existing record.

use chrono::{Datelike, NaiveDate};

/// SIG refuses or cuts longer texts (varchar 255).
pub const MAX_TEXT: usize = 255;

/// One line of printable text: control characters and repeated blanks removed.
pub fn text(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|c| if c.is_control() || c.is_whitespace() { ' ' } else { c })
        .filter(|c| !matches!(*c, '\u{FEFF}' | '\u{200B}' | '\u{FFFE}' | '\u{FFFF}'))
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    // SIG reads the text "NULL" as an empty cell.
    if cleaned.eq_ignore_ascii_case("null") { String::new() } else { cleaned }
}

pub fn truncate(value: &str, max: usize) -> (String, bool) {
    if value.chars().count() <= max {
        (value.to_string(), false)
    } else {
        (value.chars().take(max).collect::<String>().trim_end().to_string(), true)
    }
}

/// Number written by ODBC (".418100"), TDS ("0.4181") or typed by the user ("1 234,5").
pub fn number(value: &str) -> Option<f64> {
    let compact: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return None;
    }
    let dotted = if compact.contains(',') && !compact.contains('.') {
        compact.replace(',', ".")
    } else {
        compact
    };
    dotted.parse::<f64>().ok().filter(|n| n.is_finite())
}

pub fn round(value: f64, decimals: i32) -> f64 {
    let factor = 10f64.powi(decimals);
    let scaled = value * factor;
    // 1.005 is stored as 1.00499…: the tiny shift gives the commercial rounding back.
    let result = (scaled + scaled.signum() * 1e-6).round() / factor;
    if result == 0.0 { 0.0 } else { result }
}

/// "2025-03-31" → a date SIG accepts (1950 to 2100).
pub fn date(value: &str) -> Option<NaiveDate> {
    let day = value.get(..10)?;
    NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .ok()
        .filter(|d| (1950..=2100).contains(&d.year()))
}

/// Same result as References::sansEspace of SIG: "CH-1", "CH 1" and "ch1" are one code.
pub fn code_key(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '.' && *c != '-')
        .collect::<String>()
        .to_ascii_uppercase()
}

/// Same result as Valeur::cle of SIG: names compared without case, accents or punctuation.
pub fn name_key(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '%' => out.push_str(" pourcent "),
            '°' | 'º' => out.push(' '),
            c if c.is_ascii_alphanumeric() => out.push(c.to_ascii_lowercase()),
            c if c.is_ascii() => out.push(' '),
            c => match ascii(c) {
                Some(s) => out.push_str(s),
                // Punctuation separates words; an unknown letter still makes the name different.
                None if c.is_alphanumeric() => out.extend(c.to_lowercase()),
                None => out.push(' '),
            },
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn ascii(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ä' | 'À' | 'Á' | 'Â' | 'Ã' | 'Å' | 'Ä' => "a",
        'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => "i",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => "o",
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => "u",
        'ý' | 'ÿ' | 'Ý' | 'Ÿ' => "y",
        'ç' | 'Ç' => "c",
        'ñ' | 'Ñ' => "n",
        'œ' | 'Œ' => "oe",
        'æ' | 'Æ' => "ae",
        'ß' => "ss",
        _ => return None,
    })
}

pub fn is_email(value: &str) -> bool {
    let Some((user, domain)) = value.split_once('@') else {
        return false;
    };
    let part = |s: &str| !s.is_empty() && !s.starts_with('.') && !s.ends_with('.') && !s.contains("..");
    part(user)
        && part(domain)
        && domain.contains('.')
        && user.chars().all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+/=?^_`{|}~.-".contains(c))
        && domain.split('.').all(|label| {
            !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_from_every_source() {
        assert_eq!(number(".418100"), Some(0.4181));
        assert_eq!(number("1 234,5"), Some(1234.5));
        assert_eq!(number("-3"), Some(-3.0));
        assert_eq!(number("abc"), None);
        assert_eq!(number(""), None);
        assert_eq!(round(1.005, 2), 1.01);
        assert_eq!(round(-0.001, 2).to_string(), "0");
    }

    #[test]
    fn keys_match_the_ones_of_sig() {
        assert_eq!(code_key("ch-1 .2"), "CH12");
        assert_eq!(name_key("Société Générale & Œuvre n° 5"), "societe generale oeuvre n 5");
        assert_eq!(name_key("L’Écrin d'Or"), "l ecrin d or");
    }

    #[test]
    fn texts_dates_and_emails() {
        assert_eq!(text("  Chaîne\r\n\tor\u{0} "), "Chaîne or");
        assert_eq!(text(" null "), "");
        assert_eq!(truncate("éàü", 2), ("éà".to_string(), true));
        assert!(date("1753-01-01").is_none());
        assert_eq!(date("2025-03-31 00:00:00").unwrap().to_string(), "2025-03-31");
        assert!(is_email("a.b@c-d.bf"));
        assert!(!is_email("a b@c.bf") && !is_email("a@b") && !is_email("@b.c"));
    }
}
