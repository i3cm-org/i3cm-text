// Helpers every i3cm Typst template can import: `#import "/i3cm.typ": *`.
//
// Numbers, money and dates follow the same rules as the DOCX filters (src/format.rs).
// The locale comes from the render options (`sys.inputs.locale`), the date of the document
// from `sys.inputs.today`; templates never read a clock.

#let locale = sys.inputs.at("locale", default: "de-DE")
#let today = sys.inputs.at("today", default: "2026-01-01")

// The data of the document (the same as `json("/data.json")`).
#let data = json("/data.json")

#let _style(loc) = {
  let l = lower(loc.replace("_", "-"))
  if l.starts-with("de-ch") { (dec: ".", grp: "'", after: true, lang: "de") }
  else if l.starts-with("de") { (dec: ",", grp: ".", after: true, lang: "de") }
  else if l.starts-with("fr") { (dec: ",", grp: "\u{202f}", after: true, lang: "fr") }
  else { (dec: ".", grp: ",", after: false, lang: "en") }
}

// `number(1234.5)` → "1.234,50" (de). Rounds half away from zero.
#let number(value, decimals: 2, locale: locale) = {
  let s = _style(locale)
  let scaled = calc.round(calc.abs(float(value)) * calc.pow(10, decimals) + 1e-7)
  let negative = value < 0 and scaled != 0
  let digits = str(int(scaled))
  let (ip, fp) = if decimals == 0 { (digits, "") }
    else if digits.len() > decimals {
      (digits.slice(0, digits.len() - decimals), digits.slice(digits.len() - decimals))
    } else { ("0", "0" * (decimals - digits.len()) + digits) }
  let out = if negative { "-" } else { "" }
  let n = ip.len()
  for (i, c) in ip.clusters().enumerate() {
    if i > 0 and calc.rem(n - i, 3) == 0 { out += s.grp }
    out += c
  }
  if decimals > 0 { out += s.dec + fp }
  out
}

#let _symbols = (EUR: "€", USD: "$", GBP: "£", CHF: "CHF", JPY: "¥")

// `money(1216)` → "1.216,00 €" (de), "€1,216.00" (en).
#let money(value, currency: "EUR", locale: locale) = {
  let s = _style(locale)
  let n = number(value, decimals: if currency == "JPY" { 0 } else { 2 }, locale: locale)
  let sym = _symbols.at(currency, default: currency)
  if s.after { n + "\u{a0}" + sym }
  else if n.starts-with("-") { "-" + sym + n.slice(1) }
  else { sym + n }
}

#let _months = (
  de: ("Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September",
       "Oktober", "November", "Dezember"),
  en: ("January", "February", "March", "April", "May", "June", "July", "August", "September",
       "October", "November", "December"),
  fr: ("janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre",
       "octobre", "novembre", "décembre"),
)

#let _pad(n) = if n < 10 { "0" + str(n) } else { str(n) }

// `date("2026-11-29")` → "29.11.2026"; `date(…, style: "long")` → "29. November 2026".
#let date(iso, style: "short", locale: locale) = {
  let s = _style(locale)
  let parts = iso.slice(0, 10).split("-").map(int)
  let (y, m, d) = (parts.at(0), parts.at(1), parts.at(2))
  let month = _months.at(s.lang).at(m - 1)
  if s.lang == "de" {
    if style == "long" { str(d) + ". " + month + " " + str(y) } else { _pad(d) + "." + _pad(m) + "." + str(y) }
  } else if s.lang == "fr" {
    if style == "long" { str(d) + " " + month + " " + str(y) } else { _pad(d) + "/" + _pad(m) + "/" + str(y) }
  } else {
    if style == "long" { month + " " + str(d) + ", " + str(y) } else { _pad(m) + "/" + _pad(d) + "/" + str(y) }
  }
}
