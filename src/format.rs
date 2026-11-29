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
        let (lang, region) = tag.split_once('-').unwrap_or((tag.as_str(), ""));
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

/// Formats `value` with exactly `decimals` digits after the separator, rounding half away
/// from zero, with group separators.
pub fn number(value: f64, decimals: u32, locale: &Locale) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let scale = 10f64.powi(decimals as i32);
    // Round on the scaled value; add a tiny epsilon against 1.005 * 100 = 100.49999…
    let scaled = (value.abs() * scale + 1e-7).round();
    let negative = value < 0.0 && scaled != 0.0;
    let digits = format!("{:.0}", scaled);
    let (int_part, frac_part) = if decimals == 0 {
        (digits.as_str(), "")
    } else if digits.len() as u32 > decimals {
        digits.split_at(digits.len() - decimals as usize)
    } else {
        ("0", digits.as_str())
    };
    let frac_part = format!("{:0>width$}", frac_part, width = decimals as usize);
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    let len = int_part.len();
    for (i, c) in int_part.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(locale.group);
        }
        out.push(c);
    }
    if decimals > 0 {
        out.push(locale.decimal);
        out.push_str(&frac_part);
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
    let mut it = s.split('-');
    let y = it.next()?.parse().ok()?;
    let m: u8 = it.next()?.parse().ok()?;
    let d: u8 = it.next()?.parse().ok()?;
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m, d))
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
    }
}
