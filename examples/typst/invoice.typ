// Invoice. Data: examples/data/invoice.json. Amounts come from the data; the template only
// formats them, it does not compute.
#import "/i3cm.typ": data, money, number, date

#let s = data.sender
#let c = data.customer
#let inv = data.invoice
#let cur = inv.currency
#set document(title: "Rechnung " + inv.number)
#set page(paper: "a4", margin: (left: 25mm, right: 20mm, top: 25mm, bottom: 32mm),
  footer: context [
    #set text(7.5pt, fill: luma(90))
    #grid(columns: (1fr, 1fr, auto), gutter: 4mm,
      [#s.name \ #s.street \ #s.city],
      [USt-IdNr. #s.vat_id \ #s.register],
      [IBAN #s.iban \ BIC #s.bic \ Seite #counter(page).display() von #counter(page).final().first()])
  ])
#set text(font: "Libertinus Serif", size: 10.5pt, lang: "de", region: "DE")

#grid(columns: (1fr, auto),
  [
    #v(14mm)
    #text(7pt)[#s.name · #s.street · #s.city] \
    #c.company \ #c.name \ #c.street \ #c.city
  ],
  image("logo.png", width: 45mm),
)

#v(10mm)
#grid(columns: (1fr, auto),
  text(16pt, weight: "bold")[Rechnung #inv.number],
  table(columns: 2, stroke: none, inset: (x: 0pt, y: 2pt), column-gutter: 6mm,
    [Rechnungsdatum], align(right, date(inv.date)),
    [Kundennummer], align(right, c.number),
    [Leistungszeitraum], align(right, inv.service_period),
  ),
)
#v(6mm)

#table(
  columns: (8mm, 1fr, 16mm, 18mm, 24mm, 26mm),
  align: (right, left, right, left, right, right),
  stroke: (x, y) => if y == 0 { (bottom: 0.6pt) } else { (bottom: 0.3pt + luma(200)) },
  table.header([*Pos.*], [*Leistung*], [*Menge*], [*Einheit*], [*Einzelpreis*], [*Betrag*]),
  ..data.items.map(it => (
    str(it.pos), it.text.split("\n").join([ \ ]), number(it.quantity, decimals: 0), it.unit,
    money(it.unit_price, currency: cur), money(it.total, currency: cur),
  )).flatten()
)

#align(right, table(columns: (auto, 30mm), stroke: none, align: (left, right),
  [Nettobetrag], money(data.net, currency: cur),
  ..data.taxes.map(t => ([zzgl. #t.rate % USt. auf #money(t.base, currency: cur)], money(t.amount, currency: cur))).flatten(),
  table.hline(stroke: 0.6pt),
  [*Rechnungsbetrag*], [*#money(data.gross, currency: cur)*],
))

#v(4mm)
Zahlbar bis #date(inv.due_date) ohne Abzug.
#if "discount" in data and data.discount != none [
  Bei Zahlung bis #date(data.discount.until) gewähren wir #data.discount.percent % Skonto
  (#money(data.discount.amount, currency: cur)).
]

#if "note" in data [#v(2mm) #data.note]
