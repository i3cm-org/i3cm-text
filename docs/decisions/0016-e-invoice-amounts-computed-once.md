# 0016 — E-invoice amounts are computed once; templates cannot attach files

- Status: accepted (recorded from the implementation)
- Recorded: 2026-12-05

## Context

A Factur-X invoice is a PDF/A-3b with an embedded XML invoice. The picture and the XML must not
differ, and a template must not be able to slip in a second or forged `factur-x.xml` or any
other attachment.

## Decision

1. The engine reads the invoice from the data, checks it, computes every amount once in decimal
   arithmetic, and gives the same values to the template and to the XML. Amounts given in the data
   must agree.
2. Only the engine attaches files; a template that calls `pdf.attach` is refused, and the name
   `factur-x.xml` is reserved.
3. The PDF post-processing reads only structure and refuses layouts it does not expect.

### Amendment: VAT booked from gross prices

A seller who prices gross takes the VAT out of the gross sum of each rate, and that amount can
lie one cent from base times rate (15.00 at 19 %: 12.61 and 2.39, where base times rate gives
2.40). The data may give the VAT per category and rate in `totals.taxes`; the engine takes it
when it lies at most 0.01 from base times rate (rounded to two decimals) with the sign of the base (0 without VAT or
base), and refuses it otherwise. Every other amount is still computed. The given VAT goes to the
template and to the XML alike, so point 1's guarantee that picture and XML agree holds. The
validation rules of EN 16931 and XRechnung accept such amounts.

## Alternatives considered

- **Take amounts from the data:** picture and XML could disagree.
- **Let templates attach the XML:** forgery would be possible.

## Consequences

E-invoices are offered for Typst templates only, in PDF/A-3b, profiles EN16931 and BASIC. Typst is
pinned to an exact version because the post-processing depends on its layout. Whether an invoice
must carry an e-invoice is up to the module that owns invoices.
