// Helpers every i3cm Typst template can import: `#import "/i3cm.typ": *`.
//
// Numbers, money and dates follow the same rules as the DOCX filters (src/format.rs).
// The locale comes from the render options (`sys.inputs.locale`), the date of the document
// from `sys.inputs.today`; templates never read a clock.

#let locale = sys.inputs.at("locale", default: "de-DE")
#let today = sys.inputs.at("today", default: "2026-01-01")

// The data of the document (the same as `json("/data.json")`).
#let data = json("/data.json")

// The same table as `Locale::parse` in format.rs: language before the first "-", region after.
#let _style(loc) = {
  let parts = lower(loc.replace("_", "-")).split("-")
  let lang = parts.at(0)
  let region = parts.at(1, default: "")
  if lang == "de" and region == "ch" { (dec: ".", grp: "'", after: true, lang: "de") }
  else if lang == "de" { (dec: ",", grp: ".", after: true, lang: "de") }
  else if lang == "fr" { (dec: ",", grp: "\u{202f}", after: true, lang: "fr") }
  else { (dec: ".", grp: ",", after: false, lang: "en") }
}

// `number(1234.5)` → "1.234,50" (de). At most 10 decimals. Rounds half away from zero on the
// shortest decimal form of the value (`1.005` → "1,01"), like the Rust filters.
#let number(value, decimals: 2, locale: locale) = {
  assert(type(decimals) == int and decimals >= 0 and decimals <= 10,
    message: "number: decimals must be 0 to 10")
  let s = _style(locale)
  let v = float(value)
  // str() of a float is its shortest form, without exponent.
  let parts = str(calc.abs(v)).split(".")
  let ip = parts.at(0)
  let fp = parts.at(1, default: "")
  let digits = (ip + (fp + "0" * decimals).slice(0, decimals)).clusters().map(int)
  if fp.len() > decimals and int(fp.at(decimals)) >= 5 {
    let i = digits.len() - 1
    let carry = true
    while carry and i >= 0 {
      if digits.at(i) == 9 { digits.at(i) = 0; i -= 1 } else { digits.at(i) += 1; carry = false }
    }
    if carry { digits.insert(0, 1) }
  }
  let negative = v < 0 and digits.any(d => d != 0)
  let n = digits.len() - decimals
  let out = if negative { "-" } else { "" }
  for i in range(n) {
    if i > 0 and calc.rem(n - i, 3) == 0 { out += s.grp }
    out += str(digits.at(i))
  }
  if decimals > 0 { out += s.dec + digits.slice(n).map(str).join() }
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
  assert(type(iso) == str and iso.len() >= 10, message: "date: expected YYYY-MM-DD, got " + repr(iso))
  let parts = iso.slice(0, 10).split("-")
  assert(parts.len() == 3 and parts.map(p => p.len()) == (4, 2, 2)
      and parts.all(p => p.clusters().all(c => "0123456789".contains(c))),
    message: "date: expected YYYY-MM-DD, got " + repr(iso))
  let (y, m, d) = parts.map(int)
  let leap = calc.rem(y, 4) == 0 and (calc.rem(y, 100) != 0 or calc.rem(y, 400) == 0)
  let days = (31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31)
  assert(m >= 1 and m <= 12 and d >= 1 and d <= days.at(m - 1), message: "date: no such day: " + iso)
  let month = _months.at(s.lang).at(m - 1)
  if s.lang == "de" {
    if style == "long" { str(d) + ". " + month + " " + str(y) } else { _pad(d) + "." + _pad(m) + "." + str(y) }
  } else if s.lang == "fr" {
    if style == "long" { str(d) + " " + month + " " + str(y) } else { _pad(d) + "/" + _pad(m) + "/" + str(y) }
  } else {
    if style == "long" { month + " " + str(d) + ", " + str(y) } else { _pad(m) + "/" + _pad(d) + "/" + str(y) }
  }
}
