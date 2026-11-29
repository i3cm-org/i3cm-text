// Letter after DIN 5008, form B. Data: examples/data/letter.json.
#import "/i3cm.typ": data, date

#let s = data.sender
#set document(title: data.subject)
#set page(paper: "a4", margin: (left: 25mm, right: 20mm, top: 27mm, bottom: 30mm),
  footer: context [
    #set text(7.5pt, fill: luma(90))
    #grid(columns: (1fr, 1fr, 1fr), gutter: 4mm,
      [#s.name \ #s.street \ #s.city],
      [Telefon #s.phone \ #s.email],
      [IBAN #s.iban \ #s.register])
  ])
#set text(font: "Libertinus Serif", size: 11pt, lang: "de", region: "DE")
#set par(justify: true)

#place(top + right, dx: 0mm, dy: -10mm, image("logo.png", width: 45mm))

// Address field: 45 mm from the top edge, 85 × 45 mm.
#place(top + left, dy: 18mm, block(width: 85mm, height: 45mm)[
  #text(7pt)[#s.name · #s.street · #s.city]
  #v(2mm)
  #let r = data.recipient
  #r.company \
  #r.name \
  #r.street \
  #r.city
])

#v(68mm)
#align(right)[Hamburg, #date(data.date, style: "long")]
#v(4mm)
#if "reference" in data [#text(9pt)[#data.reference] \ ]
*#data.subject*
#v(4mm)

#data.salutation

#for para in data.paragraphs [
  #para

]

#data.closing
#v(12mm)
#for line in data.signer.split("\n") [#line \ ]

#if data.at("enclosures", default: ()).len() > 0 [
  #v(6mm)
  #text(9pt)[*Anlagen* \ #data.enclosures.join([ \ ])]
]
