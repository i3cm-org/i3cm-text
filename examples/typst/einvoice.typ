// Invoice with an embedded e-invoice (Factur-X). Data: examples/data/einvoice.json, in the
// fixed form of an e-invoice. The amounts (lines[].total, totals) are computed by the engine
// from the same data it writes into the XML; the template only shows them.
#import "/i3cm.typ": data, money, number, date

#let s = data.seller
#let b = data.buyer
#let inv = data.invoice
#let pay = data.at("payment", default: (:))
#let cur = inv.currency
#let t = data.totals
// optional fields of the invoice form: shown only when present
#let opt(d, key) = d.at(key, default: none)
#let lines(..parts) = parts.pos().filter(x => x != none and x != "").join(linebreak())
#let town(p) = (opt(p, "postcode"), opt(p, "city")).filter(x => x != none).join(" ")
#let place(p) = lines(opt(p, "street"), town(p))
#set document(title: "Rechnung " + inv.number)
#set page(paper: "a4", margin: (left: 25mm, right: 20mm, top: 25mm, bottom: 32mm),
  footer: context [
    #set text(7.5pt, fill: luma(90))
    #grid(columns: (1fr, 1fr, auto), gutter: 4mm,
      lines(s.name, place(s)),
      lines(
        if opt(s, "vatId") != none [USt-IdNr. #s.vatId],
        if opt(s, "taxNumber") != none [Steuernummer #s.taxNumber],
        opt(s, "registration"),
      ),
      lines(
        if opt(pay, "iban") != none [IBAN #pay.iban],
        if opt(pay, "bic") != none [BIC #pay.bic],
        [Seite #counter(page).display() von #counter(page).final().first()],
      ))
  ])
#set text(font: "Libertinus Serif", size: 10.5pt, lang: "de", region: "DE")

#grid(columns: (1fr, auto),
  [
    #v(14mm)
    #text(7pt)[#(s.name, opt(s, "street"), town(s)).filter(x => x != none).join(" · ")] \
    #lines(b.name, place(b))
  ],
  image("logo.png", width: 45mm),
)

#v(10mm)
#let facts = (
  ([Rechnungsdatum], date(inv.date)),
  if opt(b, "number") != none { ([Kundennummer], b.number) },
  if opt(inv, "orderReference") != none { ([Ihre Bestellung], inv.orderReference) },
  if opt(inv, "period") != none { ([Leistungszeitraum], [#date(inv.period.start) – #date(inv.period.end)]) },
).filter(x => x != none)
#grid(columns: (1fr, auto),
  text(16pt, weight: "bold")[#if opt(inv, "type") == "381" [Gutschrift] else [Rechnung] #inv.number],
  table(columns: 2, stroke: none, inset: (x: 0pt, y: 2pt), column-gutter: 6mm,
    ..facts.map(((k, v)) => (k, align(right, v))).flatten(),
  ),
)
#v(6mm)

#table(
  columns: (8mm, 1fr, 14mm, 16mm, 22mm, 12mm, 24mm),
  align: (right, left, right, left, right, right, right),
  stroke: (x, y) => if y == 0 { (bottom: 0.6pt) } else { (bottom: 0.3pt + luma(200)) },
  table.header([*Pos.*], [*Leistung*], [*Menge*], [*Einheit*], [*Einzelpreis*], [*USt.*], [*Betrag*]),
  ..data.lines.enumerate().map(((i, l)) => (
    str(i + 1),
    [#l.name #if opt(l, "description") != none [\ #text(9pt, l.description)]],
    number(l.quantity), if opt(l, "unitName") != none { l.unitName } else { l.unit },
    money(l.unitPrice, currency: cur), [#l.vatRate %], money(l.total, currency: cur),
  )).flatten()
)

#align(right, table(columns: (auto, 30mm), stroke: none, align: (left, right),
  [Nettobetrag], money(t.net, currency: cur),
  ..t.taxes.map(x => (
    if x.amount == 0 [USt. #x.category auf #money(x.base, currency: cur)] else [zzgl. #x.rate % USt. auf #money(x.base, currency: cur)],
    money(x.amount, currency: cur),
  )).flatten(),
  table.hline(stroke: 0.6pt),
  [*Rechnungsbetrag*], [*#money(t.gross, currency: cur)*],
))

#let reasons = opt(inv, "exemptionReasons")
#if reasons != none [#v(2mm) #reasons.values().join(linebreak())]

#v(4mm)
#if opt(inv, "paymentTerms") != none [#inv.paymentTerms] else if opt(inv, "dueDate") != none [Zahlbar bis #date(inv.dueDate).]

#if opt(inv, "note") != none [#v(2mm) #inv.note]
