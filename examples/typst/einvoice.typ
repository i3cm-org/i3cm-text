// Invoice with an embedded e-invoice (Factur-X). Data: examples/data/einvoice.json, in the
// fixed form of an e-invoice. The amounts (lines[].total, totals) are computed by the engine
// from the same data it writes into the XML; the template only shows them.
#import "/i3cm.typ": data, money, number, date

#let s = data.seller
#let b = data.buyer
#let inv = data.invoice
#let cur = inv.currency
#let t = data.totals
#set document(title: "Rechnung " + inv.number)
#set page(paper: "a4", margin: (left: 25mm, right: 20mm, top: 25mm, bottom: 32mm),
  footer: context [
    #set text(7.5pt, fill: luma(90))
    #grid(columns: (1fr, 1fr, auto), gutter: 4mm,
      [#s.name \ #s.street \ #s.postcode #s.city],
      [USt-IdNr. #s.vatId \ #s.at("registration", default: "")],
      [IBAN #data.payment.iban \ BIC #data.payment.bic \ Seite #counter(page).display() von #counter(page).final().first()])
  ])
#set text(font: "Libertinus Serif", size: 10.5pt, lang: "de", region: "DE")

#grid(columns: (1fr, auto),
  [
    #v(14mm)
    #text(7pt)[#s.name · #s.street · #s.postcode #s.city] \
    #b.name \ #b.street \ #b.postcode #b.city
  ],
  image("logo.png", width: 45mm),
)

#v(10mm)
#grid(columns: (1fr, auto),
  text(16pt, weight: "bold")[Rechnung #inv.number],
  table(columns: 2, stroke: none, inset: (x: 0pt, y: 2pt), column-gutter: 6mm,
    [Rechnungsdatum], align(right, date(inv.date)),
    [Kundennummer], align(right, b.at("number", default: "")),
    [Ihre Bestellung], align(right, inv.at("orderReference", default: "")),
    [Leistungszeitraum], align(right, [#date(inv.period.start) – #date(inv.period.end)]),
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
    [#l.name #if "description" in l [\ #text(9pt, l.description)]],
    number(l.quantity), l.at("unitName", default: l.unit),
    money(l.unitPrice, currency: cur), [#l.vatRate %], money(l.total, currency: cur),
  )).flatten()
)

#align(right, table(columns: (auto, 30mm), stroke: none, align: (left, right),
  [Nettobetrag], money(t.net, currency: cur),
  ..t.taxes.map(x => ([zzgl. #x.rate % USt. auf #money(x.base, currency: cur)], money(x.amount, currency: cur))).flatten(),
  table.hline(stroke: 0.6pt),
  [*Rechnungsbetrag*], [*#money(t.gross, currency: cur)*],
))

#v(4mm)
#inv.paymentTerms

#if "note" in inv [#v(2mm) #inv.note]
