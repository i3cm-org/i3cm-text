//! Locale-aware formatting of numbers, money and dates.
//!
//! Templates should not format numbers themselves: the same rules have to hold in every
//! template format, and amounts must match what the data says to the cent. These functions
//! are what the DOCX filters call; the Typst helper module `i3cm.typ` follows the same rules.
//!
//! Only a small set of locales is built in. Unknown locales fall back to `en`.

/// Separators and patterns of one locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Locale {
    pub decimal: char,
    pub group: char,
    /// `true`: `1.234,56 €`; `false`: `€1,234.56`.
    pub currency_after: bool,
    pub lang: &'static str,
}

impl Locale {
    /// Looks a locale up by tag (`de`, `de-DE`, `de-AT`, `de-CH`, `en`, `en-US`, `en-GB`, `fr`).
    pub fn parse(tag: &str) -> Locale {
        let tag = tag.replace('_', "-").to_ascii_lowercase();
        let mut parts = tag.split('-');
        let lang = parts.next().unwrap_or("");
        let region = parts.next().unwrap_or("");
        match (lang, region) {
            ("de", "ch") => Locale {
                decimal: '.',
                group: '\'',
                currency_after: true,
                lang: "de",
            },
            ("de", _) => Locale {
                decimal: ',',
                group: '.',
                currency_after: true,
                lang: "de",
            },
            ("fr", _) => Locale {
                decimal: ',',
                group: '\u{202f}',
                currency_after: true,
                lang: "fr",
            },
            _ => Locale {
                decimal: '.',
                group: ',',
                currency_after: false,
                lang: "en",
            },
        }
    }
}

/// Most digits after the separator that [`number`] writes.
pub const MAX_DECIMALS: u32 = 10;

/// Formats `value` with exactly `decimals` digits after the separator (at most
/// [`MAX_DECIMALS`]), with group separators.
///
/// Rounds half away from zero on the shortest decimal form of the value, the one a person
/// reads (`1.005` → `1.01`, `1.004999999` → `1.00`), not on its binary approximation. The Typst
/// helpers in `i3cm.typ` follow the same rule.
pub fn number(value: f64, decimals: u32, locale: &Locale) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let decimals = decimals.min(MAX_DECIMALS) as usize;
    // `Display` of f64 is the shortest form that reads back the same, never with an exponent.
    let repr = format!("{}", value.abs());
    let (ip, fp) = repr.split_once('.').unwrap_or((repr.as_str(), ""));
    let mut digits: Vec<u8> = ip
        .bytes()
        .chain(fp.bytes().chain(std::iter::repeat(b'0')).take(decimals))
        .map(|b| b - b'0')
        .collect();
    if fp.as_bytes().get(decimals).is_some_and(|&d| d >= b'5') {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let negative = value < 0.0 && digits.iter().any(|&d| d != 0);
    let int_len = digits.len() - decimals;
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    for (i, d) in digits[..int_len].iter().enumerate() {
        if i > 0 && (int_len - i).is_multiple_of(3) {
            out.push(locale.group);
        }
        out.push((b'0' + d) as char);
    }
    if decimals > 0 {
        out.push(locale.decimal);
        out.extend(digits[int_len..].iter().map(|d| (b'0' + d) as char));
    }
    out
}

/// The symbol of a currency code, or the code itself.
pub fn currency_symbol(code: &str) -> &str {
    match code {
        "EUR" => "€",
        "USD" => "$",
        "GBP" => "£",
        "CHF" => "CHF",
        "JPY" => "¥",
        other => other,
    }
}

/// Formats an amount of money: `1.234,50 €` (de), `€1,234.50` (en).
pub fn money(value: f64, currency: &str, locale: &Locale) -> String {
    let decimals = if currency == "JPY" { 0 } else { 2 };
    let n = number(value, decimals, locale);
    let sym = currency_symbol(currency);
    if locale.currency_after {
        format!("{n}\u{a0}{sym}")
    } else if let Some(rest) = n.strip_prefix('-') {
        format!("-{sym}{rest}")
    } else {
        format!("{sym}{n}")
    }
}

const MONTHS_DE: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_FR: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

/// Parses `YYYY-MM-DD` (anything after the date, such as a time, is ignored).
pub fn parse_date(s: &str) -> Option<(i32, u8, u8)> {
    let s = s.get(..10)?;
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    if !(digits(0..4) && b[4] == b'-' && digits(5..7) && b[7] == b'-' && digits(8..10)) {
        return None;
    }
    let y: i32 = s[0..4].parse().ok()?;
    let m: u8 = s[5..7].parse().ok()?;
    let d: u8 = s[8..10].parse().ok()?;
    if !(1..=12).contains(&m) || d == 0 {
        return None;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (d <= days).then_some((y, m, d))
}

/// Formats an ISO date. `style` is `short` (`29.11.2026`, `11/29/2026`, `29/11/2026`) or
/// `long` (`29. November 2026`, `November 29, 2026`, `29 novembre 2026`).
pub fn date(iso: &str, style: &str, locale: &Locale) -> Option<String> {
    let (y, m, d) = parse_date(iso)?;
    let mi = (m - 1) as usize;
    Some(match (locale.lang, style) {
        ("de", "long") => format!("{d}. {} {y}", MONTHS_DE[mi]),
        ("de", _) => format!("{d:02}.{m:02}.{y}"),
        ("fr", "long") => format!("{d} {} {y}", MONTHS_FR[mi]),
        ("fr", _) => format!("{d:02}/{m:02}/{y}"),
        (_, "long") => format!("{} {d}, {y}", MONTHS_EN[mi]),
        _ => format!("{m:02}/{d:02}/{y}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_de_and_en() {
        let de = Locale::parse("de-DE");
        let en = Locale::parse("en");
        assert_eq!(number(1234567.891, 2, &de), "1.234.567,89");
        assert_eq!(number(1234567.891, 2, &en), "1,234,567.89");
        assert_eq!(number(0.5, 0, &de), "1");
        assert_eq!(number(1.005, 2, &de), "1,01");
        assert_eq!(number(-0.001, 2, &de), "0,00");
        assert_eq!(number(-1234.5, 2, &de), "-1.234,50");
        assert_eq!(number(999.999, 2, &de), "1.000,00");
        assert_eq!(number(0.07, 2, &de), "0,07");
        assert_eq!(number(1.004999999, 2, &de), "1,00");
        assert_eq!(number(2.675, 2, &de), "2,68");
        assert_eq!(number(0.000025, 4, &de), "0,0000");
        assert_eq!(number(0.00005, 4, &de), "0,0001");
        assert_eq!(number(9.995, 2, &de), "10,00");
        assert_eq!(number(1e21, 0, &de), "1.000.000.000.000.000.000.000");
        assert_eq!(number(1.0, 1000, &de), format!("1,{}", "0".repeat(10)));
    }

    #[test]
    fn money_patterns() {
        assert_eq!(
            money(1216.0, "EUR", &Locale::parse("de")),
            "1.216,00\u{a0}€"
        );
        assert_eq!(money(-5.5, "USD", &Locale::parse("en-US")), "-$5.50");
        assert_eq!(
            money(1234.5, "CHF", &Locale::parse("de-CH")),
            "1'234.50\u{a0}CHF"
        );
    }

    #[test]
    fn dates() {
        let de = Locale::parse("de");
        assert_eq!(date("2026-11-29", "short", &de).unwrap(), "29.11.2026");
        assert_eq!(
            date("2026-03-01T10:00:00Z", "long", &de).unwrap(),
            "1. März 2026"
        );
        assert_eq!(
            date("2026-11-29", "long", &Locale::parse("en")).unwrap(),
            "November 29, 2026"
        );
        assert!(date("29.11.2026", "short", &de).is_none());
        assert!(parse_date("2026-02-29").is_none());
        assert!(parse_date("2028-02-29").is_some());
        assert!(parse_date("2026-04-31").is_none());
        assert!(parse_date("1900-02-29").is_none());
        assert!(parse_date("2000-02-29").is_some());
    }
}
