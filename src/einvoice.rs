//! Electronic invoices after EN 16931 in the syntax UN/CEFACT CII D16B, embedded in a PDF/A-3
//! as Factur-X 1.0 (ZUGFeRD 2.x): profiles EN16931 and BASIC.
//!
//! The invoice and its picture come from the same data. [`prepare`] reads the invoice from the
//! data of the template, checks it, computes every amount (line nets, the VAT breakdown, the
//! totals) in decimal arithmetic, and returns the data with the computed amounts added (for the
//! template to show) and the XML. Amounts given in the data must agree with the computed ones.
//! [`add_xmp`] adds the Factur-X metadata to the PDF Typst wrote; [`check_pdf`] checks the
//! structure of the result.
//!
//! The data (keys of the template's data):
//!
//! ```json
//! { "invoice": { "number": "R-2026-0815", "date": "2026-11-29", "currency": "EUR",
//!                "type": "380", "dueDate": "2026-12-13", "paymentTerms": "…",
//!                "period": { "start": "2026-11-01", "end": "2026-11-30" },
//!                "deliveryDate": "2026-11-30", "buyerReference": "…", "orderReference": "…",
//!                "note": "…", "exemptionReasons": { "E": "…" } },
//!   "seller": { "name": "…", "street": "…", "postcode": "…", "city": "…", "country": "DE",
//!               "vatId": "DE123456789", "taxNumber": "…", "registration": "HRB …",
//!               "email": "…", "contact": { "name": "…", "phone": "…", "email": "…" } },
//!   "buyer":  { "name": "…", "street": "…", "postcode": "…", "city": "…", "country": "DE",
//!               "vatId": "…", "number": "…", "email": "…" },
//!   "payment": { "means": "58", "iban": "…", "bic": "…", "accountName": "…" },
//!   "lines": [ { "id": "1", "name": "…", "description": "…", "sellerId": "…",
//!                "quantity": 4, "unit": "H87", "unitPrice": 62.5,
//!                "vatCategory": "S", "vatRate": 19 } ] }
//! ```
//!
//! Added for the template: `lines[i].total`, and `totals` with `net`, `tax`, `gross`, `due` and
//! `taxes` (`category`, `rate`, `base`, `amount`), all as numbers.
//!
//! The data may give `totals.taxes` themselves, one entry per VAT category and rate of the
//! lines: then the invoice carries the given amounts, each at most 0.01 from base times rate
//! (the tax a seller booked out of gross prices), and `tax`, `gross` and `due` follow from them.

use serde_json::{Map, Value, json};

use crate::{Error, Result};

/// The file name Factur-X and ZUGFeRD prescribe for the embedded invoice.
pub const FILE_NAME: &str = "factur-x.xml";

/// A Factur-X profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    En16931,
    Basic,
}

impl Profile {
    /// `factur-x-en16931` or `factur-x-basic`.
    pub fn parse(name: &str) -> Result<Profile> {
        match name {
            "factur-x-en16931" => Ok(Profile::En16931),
            "factur-x-basic" => Ok(Profile::Basic),
            other => Err(Error::new(
                "einvoice.bad_profile",
                format!("unknown e-invoice profile: {other}"),
            )
            .hint("Use factur-x-en16931 or factur-x-basic.")),
        }
    }
    fn guideline(self) -> &'static str {
        match self {
            Profile::En16931 => "urn:cen.eu:en16931:2017",
            Profile::Basic => "urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:basic",
        }
    }
    /// The conformance level in the XMP metadata.
    fn level(self) -> &'static str {
        match self {
            Profile::En16931 => "EN 16931",
            Profile::Basic => "BASIC",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Decimal numbers: integers in millionths; amounts end up with two decimals.

const SCALE: i128 = 1_000_000;
const MAX_ABS: i128 = 1_000_000_000_000 * SCALE; // 10^12, far above any invoice
/// Totals stay below 10^11: as numbers of the template (binary floating point) their cents
/// are exact up to about 9·10^13.
const MAX_TOTAL: i128 = 100_000_000_000 * SCALE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
struct Dec(i128);

impl Dec {
    fn parse(text: &str) -> Option<Dec> {
        let t = text.trim();
        let (neg, t) = match t.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, t),
        };
        let (int, frac) = t.split_once('.').unwrap_or((t, ""));
        if int.is_empty()
            || int.len() > 13
            || frac.len() > 6
            || !int.bytes().all(|b| b.is_ascii_digit())
            || !frac.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let mut v: i128 = int.parse().ok()?;
        v *= SCALE;
        if !frac.is_empty() {
            let f: i128 = frac.parse().ok()?;
            v += f * 10i128.pow(6 - frac.len() as u32);
        }
        if v > MAX_ABS {
            return None;
        }
        Some(Dec(if neg { -v } else { v }))
    }
    /// Rounded to `places` decimals, half away from zero.
    fn round(self, places: u32) -> Dec {
        let unit = 10i128.pow(6 - places);
        let half = unit / 2;
        let r = if self.0 >= 0 {
            (self.0 + half) / unit
        } else {
            -((-self.0 + half) / unit)
        };
        Dec(r * unit)
    }
    /// `p / divisor` (both exact), rounded once to `places` decimals, half away from zero;
    /// `p` is in millionths of millionths.
    fn rounded(p: i128, divisor: i128, places: u32) -> Dec {
        let unit = divisor * SCALE * 10i128.pow(6 - places);
        let half = unit / 2;
        let q = if p >= 0 {
            (p + half) / unit
        } else {
            -((-p + half) / unit)
        };
        Dec(q * 10i128.pow(6 - places))
    }
    /// The product, rounded once to `places` decimals.
    fn mul(self, other: Dec, places: u32) -> Dec {
        Dec::rounded(self.0 * other.0, 1, places)
    }
    /// `rate` percent of the number, rounded once to `places` decimals.
    fn percent(self, rate: Dec, places: u32) -> Dec {
        Dec::rounded(self.0 * rate.0, 100, places)
    }
    fn add(self, other: Dec) -> Dec {
        Dec(self.0 + other.0)
    }
    /// With exactly `places` decimals (amounts: 2).
    fn fixed(self, places: u32) -> String {
        let v = self.round(places).0;
        let neg = v < 0;
        let a = v.abs();
        let int = a / SCALE;
        let frac = (a % SCALE) / 10i128.pow(6 - places);
        let sign = if neg { "-" } else { "" };
        if places == 0 {
            format!("{sign}{int}")
        } else {
            format!("{sign}{int}.{frac:0w$}", w = places as usize)
        }
    }
    /// The shortest decimal form (quantities, rates, prices).
    fn plain(self) -> String {
        let s = self.fixed(6);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" { "0".into() } else { s.into() }
    }
    fn to_json(self) -> Value {
        serde_json::from_str(&self.plain()).unwrap_or(Value::Null)
    }
}

// ---------------------------------------------------------------------------------------------
// Reading the data.

fn bad(field: &str, what: impl Into<String>) -> Error {
    Error::new("einvoice.bad_data", format!("{field}: {}", what.into())).hint(
        "The data of an e-invoice follow a fixed form; see the e-invoice section of the README.",
    )
}

fn missing(field: &str) -> Error {
    Error::new("einvoice.missing", format!("{field} is missing")).hint(
        "The data of an e-invoice follow a fixed form; see the e-invoice section of the README.",
    )
}

struct Reader<'a> {
    obj: &'a Map<String, Value>,
    path: String,
}

impl<'a> Reader<'a> {
    fn of(v: &'a Value, path: &str) -> Result<Reader<'a>> {
        match v {
            Value::Object(obj) => Ok(Reader {
                obj,
                path: path.into(),
            }),
            Value::Null => Err(missing(path)),
            _ => Err(bad(path, "must be an object")),
        }
    }
    fn field(&self, key: &str) -> String {
        if self.path.is_empty() {
            key.into()
        } else {
            format!("{}.{key}", self.path)
        }
    }
    /// A text: trimmed, at most 1000 characters, no control characters except line feeds.
    fn text(&self, key: &str) -> Result<Option<String>> {
        match self.obj.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => {
                let s = s.trim();
                if s.is_empty() {
                    return Ok(None);
                }
                check_text(&self.field(key), s)?;
                Ok(Some(s.to_string()))
            }
            Some(Value::Number(n)) => Ok(Some(n.to_string())),
            Some(_) => Err(bad(&self.field(key), "must be a text")),
        }
    }
    /// An identifier: a text on one line of at most 200 characters.
    fn ident(&self, key: &str) -> Result<Option<String>> {
        let t = self.text(key)?;
        if t.as_ref()
            .is_some_and(|t| t.contains('\n') || t.chars().count() > 200)
        {
            return Err(bad(
                &self.field(key),
                "an identifier is one line of at most 200 characters",
            ));
        }
        Ok(t)
    }
    fn req_ident(&self, key: &str) -> Result<String> {
        self.ident(key)?.ok_or_else(|| missing(&self.field(key)))
    }
    fn req(&self, key: &str) -> Result<String> {
        self.text(key)?.ok_or_else(|| missing(&self.field(key)))
    }
    fn number(&self, key: &str) -> Result<Option<Dec>> {
        let text = match self.obj.get(key) {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::Number(n)) => {
                // JSON numbers arrive as binary floating point; beyond 15 significant digits
                // the decimal the sender meant may already be lost
                let t = n.to_string();
                let digits: String = t.chars().filter(char::is_ascii_digit).collect();
                if digits.trim_start_matches('0').trim_end_matches('0').len() > 15 {
                    return Err(bad(
                        &self.field(key),
                        format!("{t}: more than 15 digits; send the number as a text"),
                    ));
                }
                t
            }
            Some(Value::String(s)) => s.clone(),
            Some(_) => return Err(bad(&self.field(key), "must be a number")),
        };
        Dec::parse(&text).map(Some).ok_or_else(|| {
            bad(
                &self.field(key),
                format!("not a decimal number with at most 6 decimals: {text}"),
            )
        })
    }
    fn date(&self, key: &str) -> Result<Option<String>> {
        let Some(t) = self.text(key)? else {
            return Ok(None);
        };
        if t.len() != 10 || crate::format::parse_date(&t).is_none() {
            return Err(bad(&self.field(key), format!("not a date YYYY-MM-DD: {t}")));
        }
        Ok(Some(t.replace('-', "")))
    }
    fn sub(&self, key: &str) -> Result<Option<Reader<'a>>> {
        match self.obj.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => Reader::of(v, &self.field(key)).map(Some),
        }
    }
}

/// At most 1000 characters; no control characters except line feeds, and none that XML 1.0
/// forbids (U+FFFE, U+FFFF).
fn check_text(field: &str, s: &str) -> Result<()> {
    if s.chars().count() > 1000
        || s.chars()
            .any(|c| (c.is_control() && c != '\n') || matches!(c, '\u{FFFE}' | '\u{FFFF}'))
    {
        return Err(bad(field, "at most 1000 characters, no control characters"));
    }
    Ok(())
}

fn code(field: &str, value: &str, ok: impl Fn(&str) -> bool, rule: &str) -> Result<String> {
    if ok(value) {
        Ok(value.to_string())
    } else {
        Err(bad(field, format!("{rule}: {value}")))
    }
}

fn country(r: &Reader, key: &str) -> Result<String> {
    let v = r.req(key)?;
    code(
        &r.field(key),
        &v,
        |s| crate::einvoice_codes::COUNTRIES.binary_search(&s).is_ok(),
        "a country code of ISO 3166-1 (BR-CL-14)",
    )
}

/// A VAT identifier begins with the ISO code of its country (BR-CO-9).
fn vat_id(r: &Reader, key: &str) -> Result<Option<String>> {
    let Some(v) = r.text(key)? else {
        return Ok(None);
    };
    let v: String = v.chars().filter(|c| !c.is_whitespace()).collect();
    let ok = v.is_ascii()
        && v.len() >= 4
        && v.len() <= 20
        && v.as_bytes()[..2].iter().all(|b| b.is_ascii_uppercase())
        && v.bytes().all(|b| b.is_ascii_alphanumeric());
    if ok {
        Ok(Some(v))
    } else {
        Err(bad(
            &r.field(key),
            format!("a VAT identifier begins with the country code: {v}"),
        ))
    }
}

struct Address {
    street: Option<String>,
    postcode: Option<String>,
    city: Option<String>,
    country: String,
}

struct Party {
    name: String,
    address: Address,
    vat_id: Option<String>,
    tax_number: Option<String>,
    registration: Option<String>,
    number: Option<String>,
    email: Option<String>,
    contact: Option<(Option<String>, Option<String>, Option<String>)>,
}

fn party(r: &Reader, seller: bool) -> Result<Party> {
    let contact = match r.sub("contact")? {
        Some(c) => {
            let t = (c.text("name")?, c.text("phone")?, c.text("email")?);
            if t.0.is_none() && t.1.is_none() && t.2.is_none() {
                None
            } else {
                Some(t)
            }
        }
        None => None,
    };
    Ok(Party {
        name: r.req("name")?,
        address: Address {
            street: r.text("street")?,
            postcode: r.text("postcode")?,
            city: r.text("city")?,
            country: country(r, "country")?,
        },
        vat_id: vat_id(r, "vatId")?,
        tax_number: if seller { r.ident("taxNumber")? } else { None },
        registration: if seller {
            r.ident("registration")?
        } else {
            None
        },
        // BT-29 for the seller, BT-46 for the buyer
        number: r.ident(if seller { "id" } else { "number" })?,
        email: r.text("email")?,
        contact: if seller { contact } else { None },
    })
}

struct Line {
    id: String,
    name: String,
    description: Option<String>,
    seller_id: Option<String>,
    quantity: Dec,
    unit: String,
    price: Dec,
    category: String,
    rate: Dec,
    net: Dec,
}

/// VAT categories this version writes. K (intra-community) needs a delivery address and is
/// refused for now. O (not subject to VAT) stands alone in an invoice (BR-O-11 to BR-O-14).
const CATEGORIES: [&str; 6] = ["S", "Z", "E", "AE", "G", "O"];

const TYPE_CODES: [&str; 5] = ["380", "381", "384", "389", "326"];

const PAYMENT_MEANS: [&str; 6] = ["10", "30", "42", "48", "57", "58"];

/// Means of payment (UNTDID 4461), IBAN, BIC, account name.
struct Payment {
    means: String,
    iban: Option<String>,
    bic: Option<String>,
    name: Option<String>,
}

struct Invoice {
    number: String,
    type_code: String,
    date: String,
    currency: String,
    due_date: Option<String>,
    terms: Option<String>,
    period: Option<(String, String)>,
    delivery: Option<String>,
    buyer_reference: Option<String>,
    order_reference: Option<String>,
    note: Option<String>,
    reasons: Map<String, Value>,
    seller: Party,
    buyer: Party,
    payment: Option<Payment>,
    lines: Vec<Line>,
    /// (category, rate) → base, tax
    breakdown: Vec<(String, Dec, Dec, Dec)>,
    net: Dec,
    tax: Dec,
    gross: Dec,
}

impl Invoice {
    /// Whether the invoice is not subject to VAT (category O).
    fn outside(&self) -> bool {
        self.breakdown.iter().any(|b| b.0 == "O")
    }
}

fn read(data: &Value) -> Result<Invoice> {
    let root = Reader::of(data, "")?;
    let inv = root.sub("invoice")?.ok_or_else(|| missing("invoice"))?;
    let seller = party(&root.sub("seller")?.ok_or_else(|| missing("seller"))?, true)?;
    let buyer = party(&root.sub("buyer")?.ok_or_else(|| missing("buyer"))?, false)?;
    let currency = inv.req("currency")?;
    let currency = code(
        &inv.field("currency"),
        &currency,
        |s| crate::einvoice_codes::CURRENCIES.binary_search(&s).is_ok(),
        "a currency code of ISO 4217 (BR-CL-03)",
    )?;
    let type_code = inv.text("type")?.unwrap_or_else(|| "380".into());
    let type_code = code(
        &inv.field("type"),
        &type_code,
        |s| TYPE_CODES.contains(&s),
        "one of 380, 381, 384, 389, 326",
    )?;
    let period = match inv.sub("period")? {
        Some(p) => {
            let start = p.date("start")?.ok_or_else(|| missing(&p.field("start")))?;
            let end = p.date("end")?.ok_or_else(|| missing(&p.field("end")))?;
            if end < start {
                return Err(bad(&inv.field("period"), "the end lies before the start"));
            }
            Some((start, end))
        }
        None => None,
    };
    let payment = match root.sub("payment")? {
        Some(p) => {
            let means = p.text("means")?.unwrap_or_else(|| "58".into());
            let means = code(
                &p.field("means"),
                &means,
                |s| PAYMENT_MEANS.contains(&s),
                "one of 10, 30, 42, 48, 57, 58",
            )?;
            let iban = p
                .text("iban")?
                .map(|s| s.chars().filter(|c| !c.is_whitespace()).collect::<String>());
            if let Some(i) = &iban
                && !(i.len() >= 5 && i.len() <= 34 && i.bytes().all(|b| b.is_ascii_alphanumeric()))
            {
                return Err(bad(&p.field("iban"), format!("not an IBAN: {i}")));
            }
            let bic = p.ident("bic")?;
            let name = p.ident("accountName")?;
            // an account is named by its IBAN (BR-50); a name or BIC without it is no account
            if (matches!(means.as_str(), "30" | "42" | "58") || bic.is_some() || name.is_some())
                && iban.is_none()
            {
                return Err(missing(&p.field("iban")));
            }
            Some(Payment {
                means,
                iban,
                bic,
                name,
            })
        }
        None => None,
    };
    let reasons = match inv.obj.get("exemptionReasons") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(m)) => {
            let r = Reader::of(&inv.obj["exemptionReasons"], &inv.field("exemptionReasons"))?;
            let mut out = Map::new();
            for k in m.keys() {
                if !CATEGORIES.contains(&k.as_str()) {
                    return Err(bad(&r.field(k), "not a VAT category of this version"));
                }
                if let Some(t) = r.text(k)? {
                    out.insert(k.clone(), Value::String(t));
                }
            }
            out
        }
        Some(_) => {
            return Err(bad(
                &inv.field("exemptionReasons"),
                "must be an object of texts by VAT category",
            ));
        }
    };

    let Some(Value::Array(items)) = data.get("lines") else {
        return Err(missing("lines"));
    };
    if items.is_empty() {
        return Err(bad("lines", "an invoice has at least one line (BR-16)"));
    }
    if items.len() > 1000 {
        return Err(bad("lines", "at most 1000 lines"));
    }
    let mut lines = vec![];
    for (i, item) in items.iter().enumerate() {
        let r = Reader::of(item, &format!("lines[{i}]"))?;
        let quantity = r
            .number("quantity")?
            .ok_or_else(|| missing(&r.field("quantity")))?;
        let price = r
            .number("unitPrice")?
            .ok_or_else(|| missing(&r.field("unitPrice")))?;
        if price.0 < 0 {
            return Err(bad(
                &r.field("unitPrice"),
                "the net price may not be negative (BR-27)",
            ));
        }
        let unit = r.req("unit")?;
        let unit = code(
            &r.field("unit"),
            &unit,
            |s| crate::einvoice_codes::UNITS.binary_search(&s).is_ok(),
            "a unit code of UN/ECE Recommendations 20 and 21 (BR-CL-23), e.g. C62, H87, HUR, DAY, LS",
        )?;
        let category = r.text("vatCategory")?.unwrap_or_else(|| "S".into());
        let category = code(
            &r.field("vatCategory"),
            &category,
            |s| CATEGORIES.contains(&s),
            "one of S, Z, E, AE, G, O",
        )?;
        let rate = r
            .number("vatRate")?
            .ok_or_else(|| missing(&r.field("vatRate")))?;
        if (category == "S") != (rate.0 > 0) || rate.0 < 0 || rate.0 > 100 * SCALE {
            return Err(bad(
                &r.field("vatRate"),
                "the standard rate S is above 0; Z, E, AE and G have the rate 0",
            ));
        }
        let net = quantity.mul(price, 2);
        if net.0.abs() > MAX_ABS {
            return Err(bad(&r.field("quantity"), "the line amount is too large"));
        }
        if let Some(given) = r.number("total")?
            && given.round(2) != net
        {
            return Err(Error::new(
                "einvoice.amount_mismatch",
                format!(
                    "{}: {} given, {} computed",
                    r.field("total"),
                    given.fixed(2),
                    net.fixed(2)
                ),
            )
            .hint(
                "Leave the amounts out of the data; they are computed from quantity and price.",
            ));
        }
        lines.push(Line {
            id: r.ident("id")?.unwrap_or_else(|| (i + 1).to_string()),
            name: r.req("name")?,
            description: r.text("description")?,
            seller_id: r.ident("sellerId")?,
            quantity,
            unit,
            price,
            category,
            rate,
            net,
        });
    }

    let mut breakdown: Vec<(String, Dec, Dec, Dec)> = vec![];
    for l in &lines {
        match breakdown
            .iter_mut()
            .find(|(c, r, _, _)| *c == l.category && *r == l.rate)
        {
            Some(b) => b.2 = b.2.add(l.net),
            None => breakdown.push((l.category.clone(), l.rate, l.net, Dec(0))),
        }
    }
    breakdown.sort_by(|a, b| {
        (CATEGORIES.iter().position(|c| *c == a.0), a.1)
            .cmp(&(CATEGORIES.iter().position(|c| *c == b.0), b.1))
    });
    for b in breakdown.iter_mut() {
        b.3 = b.2.percent(b.1, 2);
    }
    if let Some(given) = given_taxes(data, &breakdown)? {
        for (b, amount) in breakdown.iter_mut().zip(given) {
            b.3 = amount;
        }
    }
    let net = lines.iter().fold(Dec(0), |s, l| s.add(l.net));
    let tax = breakdown.iter().fold(Dec(0), |s, b| s.add(b.3));
    let gross = net.add(tax);

    let invoice = Invoice {
        number: inv.req_ident("number")?,
        type_code,
        date: inv
            .date("date")?
            .ok_or_else(|| missing(&inv.field("date")))?,
        currency,
        due_date: inv.date("dueDate")?,
        terms: inv.text("paymentTerms")?,
        period,
        delivery: inv.date("deliveryDate")?,
        buyer_reference: inv.ident("buyerReference")?,
        order_reference: inv.ident("orderReference")?,
        note: inv.text("note")?,
        reasons,
        seller,
        buyer,
        payment,
        lines,
        breakdown,
        net,
        tax,
        gross,
    };
    business_rules(&invoice)?;
    Ok(invoice)
}

/// How far a VAT amount the data give may lie from the computed one: one cent.
const TAX_SPREAD: i128 = SCALE / 100;

fn tax_mismatch(field: &str, what: String, hint: &str) -> Error {
    Error::new("einvoice.amount_mismatch", format!("{field}: {what}")).hint(hint)
}

const HINT_SET: &str = "Give one entry for each VAT category and rate of the lines, and no other.";
const HINT_BASE: &str = "Give the base as computed from the lines, or leave it out.";
const HINT_AMOUNT: &str = "For category S the amount lies at most 0.01 from base times rate, with the sign of the base; a category without VAT, or a base of 0, has the amount 0.";

/// The VAT amounts the data give in `totals.taxes`, one per entry of the breakdown and in its
/// order; `None` when the data give none.
///
/// A seller who books gross prices takes the tax out of the gross sum of each rate; that
/// amount may lie one cent from base times rate (15.00 at 19 % books 12.61 and 2.39, base
/// times rate gives 2.40). The validators of EN 16931 accept that (BR-CO-17, BR-S-09), so a
/// given amount stands when it lies at most 0.01 from the computed one. A category without
/// tax keeps the amount 0, and so does a base of 0; an amount never has the opposite sign of
/// its base. A given base must agree exactly. `category` defaults to `S`, like
/// `lines[i].vatCategory`; an empty list gives nothing.
fn given_taxes(data: &Value, breakdown: &[(String, Dec, Dec, Dec)]) -> Result<Option<Vec<Dec>>> {
    let Some(totals) = data.get("totals").filter(|t| !t.is_null()) else {
        return Ok(None);
    };
    let totals = Reader::of(totals, "totals")?;
    let items = match totals.obj.get("taxes") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(items)) if items.is_empty() => return Ok(None),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(bad("totals.taxes", "must be a list")),
    };
    let mut given: Vec<Option<Dec>> = vec![None; breakdown.len()];
    for (i, item) in items.iter().enumerate() {
        let r = Reader::of(item, &format!("totals.taxes[{i}]"))?;
        let category = r.text("category")?.unwrap_or_else(|| "S".into());
        let rate = r.number("rate")?.ok_or_else(|| missing(&r.field("rate")))?;
        let Some(k) = breakdown
            .iter()
            .position(|(c, rt, _, _)| *c == category && *rt == rate)
        else {
            return Err(tax_mismatch(
                &r.path,
                format!("no line has VAT category {category} at {} %", rate.plain()),
                HINT_SET,
            ));
        };
        if given[k].is_some() {
            return Err(bad(
                &r.path,
                format!(
                    "VAT category {category} at {} % is given twice",
                    rate.plain()
                ),
            ));
        }
        let (_, _, base, computed) = &breakdown[k];
        if let Some(b) = r.number("base")? {
            if b.round(2) != b {
                return Err(bad(&r.field("base"), "at most two decimals"));
            }
            if b != *base {
                return Err(tax_mismatch(
                    &r.field("base"),
                    format!("{} given, {} computed", b.fixed(2), base.fixed(2)),
                    HINT_BASE,
                ));
            }
        }
        let amount = r
            .number("amount")?
            .ok_or_else(|| missing(&r.field("amount")))?;
        if amount.round(2) != amount {
            return Err(bad(&r.field("amount"), "at most two decimals"));
        }
        let fits = if category == "S" && base.0 != 0 {
            (amount.0 - computed.0).abs() <= TAX_SPREAD && amount.0.signum() * base.0.signum() >= 0
        } else {
            amount.0 == 0
        };
        if !fits {
            return Err(tax_mismatch(
                &r.field("amount"),
                format!(
                    "{} given, {} computed{}",
                    amount.fixed(2),
                    computed.fixed(2),
                    if category == "S" && base.0 != 0 {
                        " (at most 0.01 apart, with the sign of the base)"
                    } else {
                        " (must be 0)"
                    }
                ),
                HINT_AMOUNT,
            ));
        }
        given[k] = Some(amount);
    }
    if let Some(k) = given.iter().position(Option::is_none) {
        let (c, rate, _, _) = &breakdown[k];
        return Err(tax_mismatch(
            "totals.taxes",
            format!("VAT category {c} at {} % is missing", rate.plain()),
            HINT_SET,
        ));
    }
    Ok(Some(given.into_iter().flatten().collect()))
}

/// Rules of EN 16931 that the data must meet beyond their form.
fn business_rules(inv: &Invoice) -> Result<()> {
    let cats: Vec<&str> = inv.breakdown.iter().map(|b| b.0.as_str()).collect();
    let seller_tax = inv.seller.vat_id.is_some() || inv.seller.tax_number.is_some();
    if cats.iter().any(|c| matches!(*c, "S" | "Z" | "E")) && !seller_tax {
        return Err(bad(
            "seller",
            "with VAT categories S, Z or E the seller needs vatId or taxNumber (BR-S-02, BR-Z-02, BR-E-02)",
        ));
    }
    if cats.contains(&"AE") && (!seller_tax || inv.buyer.vat_id.is_none()) {
        return Err(bad(
            "buyer.vatId",
            "reverse charge (AE) needs the VAT identifiers of seller and buyer (BR-AE-02)",
        ));
    }
    // not subject to VAT: no other category in the same invoice; the VAT identifiers of seller
    // and buyer are left out of the XML (BR-O-02)
    if cats.contains(&"O") && cats.len() > 1 {
        return Err(bad(
            "lines",
            "VAT category O (not subject to VAT) cannot be combined with other categories in one invoice (BR-O-11 to BR-O-14)",
        ));
    }
    if cats.contains(&"G") && inv.seller.vat_id.is_none() {
        return Err(bad(
            "seller.vatId",
            "an export outside the EU (G) needs the seller's VAT identifier (BR-G-02)",
        ));
    }
    for c in &cats {
        if matches!(*c, "E" | "AE" | "G" | "O")
            && !inv
                .reasons
                .get(*c)
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
        {
            return Err(bad(
                &format!("invoice.exemptionReasons.{c}"),
                "VAT category without tax needs the reason of the exemption (BR-E-10, BR-AE-10, BR-G-10, BR-O-10)",
            ));
        }
    }
    // the picture shows amounts as numbers of the template; beyond 10^11 their cents are not safe
    if inv.net.0.abs() > MAX_TOTAL || inv.gross.0.abs() > MAX_TOTAL {
        return Err(bad("lines", "the invoice total exceeds 100 000 000 000"));
    }
    if inv.gross.0 < 0 || inv.tax.0 < 0 {
        return Err(bad(
            "lines",
            "the invoice total is negative; write a credit note (type 381) with positive amounts instead",
        ));
    }
    // BR-CO-26: the buyer must be able to identify the seller (an invoice of category O carries
    // no VAT identifier)
    if (inv.seller.vat_id.is_none() || inv.outside())
        && inv.seller.registration.is_none()
        && inv.seller.number.is_none()
    {
        return Err(bad(
            "seller",
            "the seller needs id, registration or vatId (BR-CO-26); with category O, id or registration",
        ));
    }
    if inv.gross.0 > 0 && inv.due_date.is_none() && inv.terms.is_none() {
        return Err(bad(
            "invoice.dueDate",
            "an amount due needs a due date or payment terms (BR-CO-25)",
        ));
    }
    Ok(())
}

/// Compares an amount the data give with the computed one.
fn agree(given: Option<Dec>, computed: Dec, field: &str) -> Result<()> {
    match given {
        Some(g) if g.round(2) != computed => Err(Error::new(
            "einvoice.amount_mismatch",
            format!(
                "{field}: {} given, {} computed",
                g.fixed(2),
                computed.fixed(2)
            ),
        )
        .hint("Leave the amounts out of the data; they are computed from the lines.")),
        _ => Ok(()),
    }
}

/// Reads and checks the invoice in `data`; returns the data with the computed amounts and the
/// XML of the invoice.
pub fn prepare(data: &Value, profile: Profile) -> Result<(Value, String)> {
    let inv = read(data)?;
    let mut out = data.clone();
    if let Some(Value::Array(lines)) = out.get_mut("lines") {
        for (l, computed) in lines.iter_mut().zip(&inv.lines) {
            l["total"] = computed.net.to_json();
        }
    }
    if let Some(t) = data.get("totals").filter(|t| !t.is_null()) {
        let r = Reader::of(t, "totals")?;
        agree(r.number("net")?, inv.net, "totals.net")?;
        agree(r.number("tax")?, inv.tax, "totals.tax")?;
        agree(r.number("gross")?, inv.gross, "totals.gross")?;
        agree(r.number("due")?, inv.gross, "totals.due")?;
    }
    out["totals"] = json!({
        "net": inv.net.round(2).to_json(),
        "tax": inv.tax.to_json(),
        "gross": inv.gross.to_json(),
        "due": inv.gross.to_json(),
        "taxes": inv.breakdown.iter().map(|(c, r, b, a)| json!({
            "category": c, "rate": r.to_json(), "base": b.to_json(), "amount": a.to_json()
        })).collect::<Vec<_>>(),
    });
    Ok((out, xml(&inv, profile)))
}

// ---------------------------------------------------------------------------------------------
// The XML.

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c => o.push(c),
        }
    }
    o
}

struct W(String);

impl W {
    fn open(&mut self, tag: &str) {
        self.0.push('<');
        self.0.push_str(tag);
        self.0.push('>');
    }
    fn close(&mut self, tag: &str) {
        self.0.push_str("</");
        self.0.push_str(tag);
        self.0.push('>');
    }
    fn el(&mut self, tag: &str, text: &str) {
        self.open(tag);
        self.0.push_str(&esc(text));
        self.close(tag);
    }
    fn opt(&mut self, tag: &str, text: &Option<String>) {
        if let Some(t) = text {
            self.el(tag, t);
        }
    }
    fn attr_el(&mut self, tag: &str, attr: &str, value: &str, text: &str) {
        self.0.push_str(&format!(
            "<{tag} {attr}=\"{}\">{}</{tag}>",
            esc(value),
            esc(text)
        ));
    }
    fn date(&mut self, tag: &str, yyyymmdd: &str) {
        self.open(tag);
        self.attr_el("udt:DateTimeString", "format", "102", yyyymmdd);
        self.close(tag);
    }
}

fn write_party(w: &mut W, tag: &str, p: &Party, profile: Profile, with_vat_id: bool) {
    w.open(tag);
    w.opt("ram:ID", &p.number);
    w.el("ram:Name", &p.name);
    if let Some(r) = &p.registration {
        w.open("ram:SpecifiedLegalOrganization");
        w.el("ram:ID", r);
        w.close("ram:SpecifiedLegalOrganization");
    }
    if profile == Profile::En16931
        && let Some((name, phone, email)) = &p.contact
    {
        w.open("ram:DefinedTradeContact");
        w.opt("ram:PersonName", name);
        if let Some(t) = phone {
            w.open("ram:TelephoneUniversalCommunication");
            w.el("ram:CompleteNumber", t);
            w.close("ram:TelephoneUniversalCommunication");
        }
        if let Some(e) = email {
            w.open("ram:EmailURIUniversalCommunication");
            w.el("ram:URIID", e);
            w.close("ram:EmailURIUniversalCommunication");
        }
        w.close("ram:DefinedTradeContact");
    }
    w.open("ram:PostalTradeAddress");
    w.opt("ram:PostcodeCode", &p.address.postcode);
    w.opt("ram:LineOne", &p.address.street);
    w.opt("ram:CityName", &p.address.city);
    w.el("ram:CountryID", &p.address.country);
    w.close("ram:PostalTradeAddress");
    if let Some(e) = &p.email {
        w.open("ram:URIUniversalCommunication");
        w.attr_el("ram:URIID", "schemeID", "EM", e);
        w.close("ram:URIUniversalCommunication");
    }
    if let Some(v) = p.vat_id.as_ref().filter(|_| with_vat_id) {
        w.open("ram:SpecifiedTaxRegistration");
        w.attr_el("ram:ID", "schemeID", "VA", v);
        w.close("ram:SpecifiedTaxRegistration");
    }
    if let Some(t) = &p.tax_number {
        w.open("ram:SpecifiedTaxRegistration");
        w.attr_el("ram:ID", "schemeID", "FC", t);
        w.close("ram:SpecifiedTaxRegistration");
    }
    w.close(tag);
}

fn xml(inv: &Invoice, profile: Profile) -> String {
    let mut w = W(String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rsm:CrossIndustryInvoice \
         xmlns:rsm=\"urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100\" \
         xmlns:qdt=\"urn:un:unece:uncefact:data:standard:QualifiedDataType:100\" \
         xmlns:ram=\"urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100\" \
         xmlns:udt=\"urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100\">",
    ));
    w.open("rsm:ExchangedDocumentContext");
    w.open("ram:GuidelineSpecifiedDocumentContextParameter");
    w.el("ram:ID", profile.guideline());
    w.close("ram:GuidelineSpecifiedDocumentContextParameter");
    w.close("rsm:ExchangedDocumentContext");

    w.open("rsm:ExchangedDocument");
    w.el("ram:ID", &inv.number);
    w.el("ram:TypeCode", &inv.type_code);
    w.date("ram:IssueDateTime", &inv.date);
    if let Some(n) = &inv.note {
        w.open("ram:IncludedNote");
        w.el("ram:Content", n);
        w.close("ram:IncludedNote");
    }
    w.close("rsm:ExchangedDocument");

    w.open("rsm:SupplyChainTradeTransaction");
    for l in &inv.lines {
        w.open("ram:IncludedSupplyChainTradeLineItem");
        w.open("ram:AssociatedDocumentLineDocument");
        w.el("ram:LineID", &l.id);
        w.close("ram:AssociatedDocumentLineDocument");
        w.open("ram:SpecifiedTradeProduct");
        if profile == Profile::En16931 {
            w.opt("ram:SellerAssignedID", &l.seller_id);
        }
        w.el("ram:Name", &l.name);
        if profile == Profile::En16931 {
            w.opt("ram:Description", &l.description);
        }
        w.close("ram:SpecifiedTradeProduct");
        w.open("ram:SpecifiedLineTradeAgreement");
        w.open("ram:NetPriceProductTradePrice");
        w.el("ram:ChargeAmount", &l.price.plain());
        w.close("ram:NetPriceProductTradePrice");
        w.close("ram:SpecifiedLineTradeAgreement");
        w.open("ram:SpecifiedLineTradeDelivery");
        w.attr_el(
            "ram:BilledQuantity",
            "unitCode",
            &l.unit,
            &l.quantity.plain(),
        );
        w.close("ram:SpecifiedLineTradeDelivery");
        w.open("ram:SpecifiedLineTradeSettlement");
        w.open("ram:ApplicableTradeTax");
        w.el("ram:TypeCode", "VAT");
        w.el("ram:CategoryCode", &l.category);
        // category O has no rate (BR-O-05)
        if l.category != "O" {
            w.el("ram:RateApplicablePercent", &l.rate.plain());
        }
        w.close("ram:ApplicableTradeTax");
        w.open("ram:SpecifiedTradeSettlementLineMonetarySummation");
        w.el("ram:LineTotalAmount", &l.net.fixed(2));
        w.close("ram:SpecifiedTradeSettlementLineMonetarySummation");
        w.close("ram:SpecifiedLineTradeSettlement");
        w.close("ram:IncludedSupplyChainTradeLineItem");
    }

    w.open("ram:ApplicableHeaderTradeAgreement");
    w.opt("ram:BuyerReference", &inv.buyer_reference);
    write_party(
        &mut w,
        "ram:SellerTradeParty",
        &inv.seller,
        profile,
        !inv.outside(),
    );
    write_party(
        &mut w,
        "ram:BuyerTradeParty",
        &inv.buyer,
        profile,
        !inv.outside(),
    );
    if let Some(o) = &inv.order_reference {
        w.open("ram:BuyerOrderReferencedDocument");
        w.el("ram:IssuerAssignedID", o);
        w.close("ram:BuyerOrderReferencedDocument");
    }
    w.close("ram:ApplicableHeaderTradeAgreement");

    w.open("ram:ApplicableHeaderTradeDelivery");
    if let Some(d) = &inv.delivery {
        w.open("ram:ActualDeliverySupplyChainEvent");
        w.date("ram:OccurrenceDateTime", d);
        w.close("ram:ActualDeliverySupplyChainEvent");
    }
    w.close("ram:ApplicableHeaderTradeDelivery");

    w.open("ram:ApplicableHeaderTradeSettlement");
    w.el("ram:InvoiceCurrencyCode", &inv.currency);
    if let Some(Payment {
        means,
        iban,
        bic,
        name,
    }) = &inv.payment
    {
        w.open("ram:SpecifiedTradeSettlementPaymentMeans");
        w.el("ram:TypeCode", means);
        if let Some(i) = iban {
            w.open("ram:PayeePartyCreditorFinancialAccount");
            w.el("ram:IBANID", i);
            if profile == Profile::En16931 {
                w.opt("ram:AccountName", name);
            }
            w.close("ram:PayeePartyCreditorFinancialAccount");
        }
        if profile == Profile::En16931
            && let Some(b) = bic
        {
            w.open("ram:PayeeSpecifiedCreditorFinancialInstitution");
            w.el("ram:BICID", b);
            w.close("ram:PayeeSpecifiedCreditorFinancialInstitution");
        }
        w.close("ram:SpecifiedTradeSettlementPaymentMeans");
    }
    for (cat, rate, base, amount) in &inv.breakdown {
        w.open("ram:ApplicableTradeTax");
        w.el("ram:CalculatedAmount", &amount.fixed(2));
        w.el("ram:TypeCode", "VAT");
        if let Some(r) = inv
            .reasons
            .get(cat)
            .and_then(Value::as_str)
            .filter(|_| cat != "S" && cat != "Z")
        {
            w.el("ram:ExemptionReason", r.trim());
        }
        w.el("ram:BasisAmount", &base.fixed(2));
        w.el("ram:CategoryCode", cat);
        if cat != "O" {
            w.el("ram:RateApplicablePercent", &rate.plain());
        }
        w.close("ram:ApplicableTradeTax");
    }
    if let Some((start, end)) = &inv.period {
        w.open("ram:BillingSpecifiedPeriod");
        w.date("ram:StartDateTime", start);
        w.date("ram:EndDateTime", end);
        w.close("ram:BillingSpecifiedPeriod");
    }
    if inv.due_date.is_some() || inv.terms.is_some() {
        w.open("ram:SpecifiedTradePaymentTerms");
        w.opt("ram:Description", &inv.terms);
        if let Some(d) = &inv.due_date {
            w.date("ram:DueDateDateTime", d);
        }
        w.close("ram:SpecifiedTradePaymentTerms");
    }
    w.open("ram:SpecifiedTradeSettlementHeaderMonetarySummation");
    w.el("ram:LineTotalAmount", &inv.net.fixed(2));
    w.el("ram:TaxBasisTotalAmount", &inv.net.fixed(2));
    w.attr_el(
        "ram:TaxTotalAmount",
        "currencyID",
        &inv.currency,
        &inv.tax.fixed(2),
    );
    w.el("ram:GrandTotalAmount", &inv.gross.fixed(2));
    w.el("ram:DuePayableAmount", &inv.gross.fixed(2));
    w.close("ram:SpecifiedTradeSettlementHeaderMonetarySummation");
    w.close("ram:ApplicableHeaderTradeSettlement");
    w.close("rsm:SupplyChainTradeTransaction");
    w.close("rsm:CrossIndustryInvoice");
    w.0.push('\n');
    w.0
}

// ---------------------------------------------------------------------------------------------
// The PDF: Factur-X metadata and a check of the structure.

const FX_NS: &str = "urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#";

fn pdf_error(what: &str) -> Error {
    Error::new(
        "einvoice.pdf_layout",
        format!("the PDF does not have the expected layout: {what}"),
    )
    .hint("This is a fault of the renderer, not of the template; report it.")
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// The classic cross-reference section at the end of a PDF.
struct Xref {
    /// where `startxref`'s number starts and ends
    pointer: (usize, usize),
    /// offset of each object (`None` for free entries), by object number
    offsets: Vec<Option<usize>>,
    /// byte positions of the offset fields in the table
    fields: Vec<usize>,
    /// the trailer dictionary
    trailer: String,
}

fn parse_xref(pdf: &[u8]) -> Result<Xref> {
    // `startxref` belongs to the last bytes of the file; text earlier in the file (a title,
    // say) is never taken for it
    let tail_from = pdf.len().saturating_sub(64);
    let sx = pdf[tail_from..]
        .windows(10)
        .rposition(|w| w == b"startxref\n")
        .map(|p| p + tail_from)
        .ok_or_else(|| pdf_error("no startxref at the end"))?;
    let num_start = sx + 10;
    let num_end = find(pdf, b"\n", num_start).ok_or_else(|| pdf_error("startxref"))?;
    if pdf[num_end..].trim_ascii() != b"%%EOF" {
        return Err(pdf_error("end of file"));
    }
    let at: usize = std::str::from_utf8(&pdf[num_start..num_end])
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .filter(|&a: &usize| a < sx)
        .ok_or_else(|| pdf_error("startxref value"))?;
    if pdf.get(at..at + 5) != Some(b"xref\n") {
        return Err(pdf_error("no classic cross-reference table"));
    }
    let line_end = find(pdf, b"\n", at + 5)
        .filter(|&e| e < sx)
        .ok_or_else(|| pdf_error("xref header"))?;
    let header =
        std::str::from_utf8(&pdf[at + 5..line_end]).map_err(|_| pdf_error("xref header"))?;
    let mut parts = header.split_whitespace();
    let (Some("0"), Some(count), None) = (
        parts.next(),
        parts.next().and_then(|n| n.parse::<usize>().ok()),
        parts.next(),
    ) else {
        return Err(pdf_error("xref subsections"));
    };
    let table_end = count
        .checked_mul(20)
        .and_then(|n| n.checked_add(line_end + 1))
        .filter(|&e| e <= sx)
        .ok_or_else(|| pdf_error("xref size"))?;
    let mut offsets = Vec::with_capacity(count);
    let mut fields = Vec::with_capacity(count);
    for n in 0..count {
        let p = line_end + 1 + n * 20;
        let entry = &pdf[p..p + 20];
        let off: usize = std::str::from_utf8(&entry[..10])
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| pdf_error("xref offset"))?;
        match entry[17] {
            b'n' if off < at => offsets.push(Some(off)),
            b'f' => offsets.push(None),
            _ => return Err(pdf_error("xref entry")),
        }
        fields.push(p);
    }
    let trailer = std::str::from_utf8(&pdf[table_end..sx])
        .map_err(|_| pdf_error("trailer"))?
        .trim()
        .to_string();
    if !trailer.starts_with("trailer") || trailer.contains("/Prev") || trailer.contains("/XRefStm")
    {
        return Err(pdf_error("more than one cross-reference section"));
    }
    Ok(Xref {
        pointer: (num_start, num_end),
        offsets,
        fields,
        trailer,
    })
}

/// The number of the object a key of a dictionary refers to (`/Key N 0 R`).
fn reference(dict: &str, key: &str) -> Option<usize> {
    let rest = &dict[dict.find(&format!("{key} "))? + key.len() + 1..];
    let (num, rest) = rest.split_once(' ')?;
    rest.starts_with("0 R").then_some(())?;
    num.parse().ok()
}

/// The dictionary of object `n`, which must start at its offset.
fn object_dict<'a>(pdf: &'a [u8], xref: &Xref, n: usize) -> Result<(usize, &'a str)> {
    let off = xref
        .offsets
        .get(n)
        .copied()
        .flatten()
        .ok_or_else(|| pdf_error("object not in the table"))?;
    let head = format!("{n} 0 obj\n<<");
    if !pdf
        .get(off..)
        .is_some_and(|rest| rest.starts_with(head.as_bytes()))
    {
        return Err(pdf_error("object not at its offset"));
    }
    let start = off + head.len() - 2;
    // the dictionary ends where the object or its stream begins; stream data may be binary
    let end = [
        find(pdf, b"\nendobj", start),
        find(pdf, b">>\nstream\n", start).map(|p| p + 2),
    ]
    .into_iter()
    .flatten()
    .min()
    .ok_or_else(|| pdf_error("object end"))?;
    let text = std::str::from_utf8(&pdf[start..end]).map_err(|_| pdf_error("object not text"))?;
    Ok((start, text))
}

/// The catalog of a PDF: its dictionary text, found through the trailer's `/Root`.
fn catalog<'a>(pdf: &'a [u8], xref: &Xref) -> Result<&'a str> {
    let root = reference(&xref.trailer, "/Root").ok_or_else(|| pdf_error("no /Root"))?;
    let (_, catalog) = object_dict(pdf, xref, root)?;
    if !catalog.starts_with("<</Type/Catalog") {
        return Err(pdf_error("root is not the catalog"));
    }
    Ok(catalog)
}

/// The uncompressed XMP stream the catalog names: where its dictionary starts, the dictionary,
/// its stated length, and where the data start and end.
fn metadata<'a>(pdf: &'a [u8], xref: &Xref) -> Result<(usize, &'a str, usize, usize, usize)> {
    let catalog = catalog(pdf, xref)?;
    let meta =
        reference(catalog, "/Metadata").ok_or_else(|| pdf_error("no metadata in the catalog"))?;
    let (dict_start, dict) = object_dict(pdf, xref, meta)?;
    let dict_len = dict.len();
    if pdf.get(dict_start + dict_len..dict_start + dict_len + 8) != Some(b"\nstream\n") {
        return Err(pdf_error("no metadata stream"));
    }
    if !dict.contains("/Type/Metadata")
        || !dict.contains("/Subtype/XML")
        || dict.contains("/Filter")
    {
        return Err(pdf_error(
            "the metadata stream is compressed or not metadata",
        ));
    }
    let old_len: usize = dict
        .split("/Length ")
        .nth(1)
        .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| pdf_error("metadata length"))?;
    let data_start = dict_start + dict_len + b"\nstream\n".len();
    let data_end = data_start
        .checked_add(old_len)
        .filter(|&e| e.checked_add(10).and_then(|f| pdf.get(e..f)) == Some(b"\nendstream"))
        .ok_or_else(|| pdf_error("metadata stream end"))?;
    Ok((dict_start, dict, old_len, data_start, data_end))
}

/// Adds the Factur-X schema to the XMP metadata of a PDF/A-3 Typst wrote, and moves the
/// cross-reference table for the changed length. The metadata stream is found by structure
/// (trailer `/Root`, catalog `/Metadata`, its `/Length`), never by searching the file; it must
/// be uncompressed and the cross-reference section a single classic table, as Typst 0.15
/// writes them. Anything else is refused.
pub fn add_xmp(pdf: &[u8], profile: Profile) -> Result<Vec<u8>> {
    let xref = parse_xref(pdf)?;
    let (dict_start, dict, old_len, data_start, data_end) = metadata(pdf, &xref)?;
    let xmp =
        std::str::from_utf8(&pdf[data_start..data_end]).map_err(|_| pdf_error("XMP not UTF-8"))?;
    if xmp.contains(FX_NS) {
        return Err(pdf_error("the XMP already has Factur-X metadata"));
    }
    // in the XMP every text of the document is escaped, so these markers are Typst's own
    let desc = "<rdf:Description rdf:about=\"\" ";
    let at = xmp.find(desc).ok_or_else(|| pdf_error("XMP description"))? + desc.len();
    let schemas_end = "</rdf:Bag></pdfaExtension:schemas>";
    let se = xmp
        .find(schemas_end)
        .ok_or_else(|| pdf_error("XMP extension schemas"))?;
    let close = "</rdf:Description></rdf:RDF>";
    let ce = xmp
        .find(close)
        .ok_or_else(|| pdf_error("XMP description end"))?;
    if !(at < se && se < ce) || xmp.matches("<rdf:Description ").count() != 1 {
        return Err(pdf_error("XMP order"));
    }
    let prop = |name: &str, desc: &str| {
        format!(
            "<rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>{name}</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>{desc}</pdfaProperty:description></rdf:li>"
        )
    };
    let schema = format!(
        "<rdf:li rdf:parseType=\"Resource\"><pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema><pdfaSchema:namespaceURI>{FX_NS}</pdfaSchema:namespaceURI><pdfaSchema:prefix>fx</pdfaSchema:prefix><pdfaSchema:property><rdf:Seq>{}{}{}{}</rdf:Seq></pdfaSchema:property></rdf:li>",
        prop("DocumentFileName", "The name of the embedded XML document"),
        prop(
            "DocumentType",
            "The type of the hybrid document in capital letters, e.g. INVOICE or ORDER"
        ),
        prop(
            "Version",
            "The actual version of the standard applying to the embedded XML document"
        ),
        prop(
            "ConformanceLevel",
            "The conformance level of the embedded XML document"
        ),
    );
    let values = format!(
        "<fx:DocumentType>INVOICE</fx:DocumentType><fx:DocumentFileName>{FILE_NAME}</fx:DocumentFileName><fx:Version>1.0</fx:Version><fx:ConformanceLevel>{}</fx:ConformanceLevel>",
        profile.level()
    );
    let mut new_xmp = String::with_capacity(xmp.len() + 2000);
    new_xmp.push_str(&xmp[..at]);
    new_xmp.push_str(&format!("xmlns:fx=\"{FX_NS}\" "));
    new_xmp.push_str(&xmp[at..se]);
    new_xmp.push_str(&schema);
    new_xmp.push_str(&xmp[se..ce]);
    new_xmp.push_str(&values);
    new_xmp.push_str(&xmp[ce..]);
    let new_dict = dict.replacen(
        &format!("/Length {old_len}"),
        &format!("/Length {}", new_xmp.len()),
        1,
    );

    let mut out = Vec::with_capacity(pdf.len() + 2100);
    out.extend_from_slice(&pdf[..dict_start]);
    out.extend_from_slice(new_dict.as_bytes());
    out.extend_from_slice(b"\nstream\n");
    out.extend_from_slice(new_xmp.as_bytes());
    // only text is added, so everything behind the stream moves back by `added`
    let added = out.len() - data_end;
    out.extend_from_slice(&pdf[data_end..]);
    for (n, field) in xref.fields.iter().enumerate() {
        if let Some(off) = xref.offsets[n]
            && off > dict_start
        {
            out[field + added..field + added + 10]
                .copy_from_slice(format!("{:010}", off + added).as_bytes());
        }
    }
    let (ns, ne) = xref.pointer;
    let start: usize = std::str::from_utf8(&pdf[ns..ne])
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .ok_or_else(|| pdf_error("startxref value"))?;
    out.splice(ns + added..ne + added, (start + added).to_string().bytes());
    Ok(out)
}

/// Checks the structure of a Factur-X PDF, following its objects from the catalog (never by
/// searching the file, so no text of the document can fake or spoil it): the catalog has an
/// output intent and exactly one associated file, a file specification of `factur-x.xml` with
/// the relationship Alternative whose embedded file is `text/xml`, and the only embedded file
/// in the name tree; the XMP the catalog names identifies PDF/A-3 and carries the Factur-X
/// schema with its extension description. It is a check of the layout, not a validation of
/// PDF/A.
pub fn check_pdf(pdf: &[u8], profile: Profile) -> Result<()> {
    let need = |cond: bool, what: &str| if cond { Ok(()) } else { Err(pdf_error(what)) };
    let xref = parse_xref(pdf)?;
    let catalog = catalog(pdf, &xref)?;
    need(catalog.contains("/OutputIntents "), "output intent")?;
    let af = catalog
        .split("/AF[")
        .nth(1)
        .and_then(|r| r.split(']').next())
        .ok_or_else(|| pdf_error("associated files in the catalog"))?;
    let refs: Vec<&str> = af.split_whitespace().collect();
    let [num, "0", "R"] = refs.as_slice() else {
        return Err(pdf_error("exactly one associated file"));
    };
    let spec_no: usize = num.parse().map_err(|_| pdf_error("associated file"))?;
    need(
        catalog.contains(&format!(
            "/EmbeddedFiles<</Names[({FILE_NAME}){spec_no} 0 R]>>"
        )),
        "the only embedded file in the name tree",
    )?;
    let (_, spec) = object_dict(pdf, &xref, spec_no)?;
    need(
        spec.starts_with(&format!("<</Type/Filespec/F({FILE_NAME})/UF({FILE_NAME})")),
        "file specification of factur-x.xml",
    )?;
    need(
        spec.contains("/AFRelationship/Alternative"),
        "relationship Alternative",
    )?;
    let file_no = reference(spec, "/EF<</F").ok_or_else(|| pdf_error("embedded file"))?;
    let (_, file) = object_dict(pdf, &xref, file_no)?;
    need(
        file.contains("/Type/EmbeddedFile") && file.contains("/Subtype/text#2Fxml"),
        "embedded file of type text/xml",
    )?;
    let (_, _, _, data_start, data_end) = metadata(pdf, &xref)?;
    let xmp =
        std::str::from_utf8(&pdf[data_start..data_end]).map_err(|_| pdf_error("XMP not UTF-8"))?;
    need(xmp.contains("<pdfaid:part>3</pdfaid:part>"), "PDF/A part 3")?;
    need(
        xmp.contains(&format!("xmlns:fx=\"{FX_NS}\"")),
        "Factur-X XMP namespace",
    )?;
    need(
        xmp.contains("<pdfaSchema:prefix>fx</pdfaSchema:prefix>"),
        "Factur-X extension schema",
    )?;
    need(
        xmp.contains(&format!(
            "<fx:DocumentFileName>{FILE_NAME}</fx:DocumentFileName>"
        )) && xmp.contains("<fx:DocumentType>INVOICE</fx:DocumentType>")
            && xmp.contains("<fx:Version>1.0</fx:Version>"),
        "Factur-X XMP values",
    )?;
    need(
        xmp.contains(&format!(
            "<fx:ConformanceLevel>{}</fx:ConformanceLevel>",
            profile.level()
        )),
        "Factur-X conformance level",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Dec;

    #[test]
    fn decimals() {
        let d = |s: &str| Dec::parse(s).unwrap();
        assert_eq!(d("62.5").mul(d("4"), 2).fixed(2), "250.00");
        assert_eq!(d("1216").percent(d("19"), 2).fixed(2), "231.04");
        // rounded once from the exact product: 0.004999 × 1.000001 lies below half a cent
        assert_eq!(d("0.004999").mul(d("1.000001"), 2).fixed(2), "0.00");
        assert_eq!(d("0.0025").mul(d("2"), 2).fixed(2), "0.01");
        assert_eq!(d("0.333333").mul(d("3"), 2).fixed(2), "1.00");
        assert_eq!(d("10.05").percent(d("7"), 2).fixed(2), "0.70");
        assert_eq!(d("0.005").round(2).fixed(2), "0.01");
        assert_eq!(d("-0.005").round(2).fixed(2), "-0.01");
        assert_eq!(d("1.10").plain(), "1.1");
        assert_eq!(d("0").plain(), "0");
        assert!(
            Dec::parse("1e3").is_none()
                && Dec::parse("1.0000001").is_none()
                && Dec::parse("").is_none()
        );
    }
}
