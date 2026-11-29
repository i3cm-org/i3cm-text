#!/usr/bin/env python3
"""Checks CII e-invoices against the Factur-X XSD of their profile and the EN 16931 Schematron.

usage: check.py --xsd-root DIR --xslt EN16931-CII-validation.xslt FILE.xml [...]

DIR holds the Factur-X schemas in folders facturx-en16931/ and facturx-basic/ (as in the
factur-x Python package); the XSLT is the compiled Schematron of the CEN validation artefacts
(tested with release en16931-cii-1.3.17). Needs lxml and saxonche. Exit status 0 when every file passes.
"""
import argparse, os, sys

from lxml import etree
from saxonche import PySaxonProcessor

SVRL = "{http://purl.oclc.org/dsdl/svrl}"
PROFILES = {
    "urn:cen.eu:en16931:2017": ("facturx-en16931", "Factur-X_EN16931.xsd"),
    "urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:basic": ("facturx-basic", "Factur-X_BASIC.xsd"),
}

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--xsd-root", required=True)
    ap.add_argument("--xslt", required=True)
    ap.add_argument("files", nargs="+")
    a = ap.parse_args()
    ok = True
    with PySaxonProcessor(license=False) as proc:
        xslt = proc.new_xslt30_processor().compile_stylesheet(stylesheet_file=os.path.abspath(a.xslt))
        for f in a.files:
            doc = etree.parse(f, etree.XMLParser(resolve_entities=False, no_network=True))
            gid = doc.findtext(".//{*}GuidelineSpecifiedDocumentContextParameter/{*}ID")
            if gid not in PROFILES:
                print(f"{f}: unknown guideline {gid}"); ok = False; continue
            folder, xsd = PROFILES[gid]
            passed = True
            schema = etree.XMLSchema(etree.parse(os.path.join(a.xsd_root, folder, xsd)))
            if not schema.validate(doc):
                passed = False
                for e in schema.error_log:
                    print(f"{f}: XSD {folder}: line {e.line}: {e.message}")
            svrl = xslt.transform_to_string(source_file=os.path.abspath(f))
            report = etree.fromstring(svrl.encode())
            failed = report.findall(f".//{SVRL}failed-assert")
            for fa in failed:
                flag = fa.get("flag", "")
                text = " ".join((fa.findtext(f"{SVRL}text") or "").split())
                print(f"{f}: {flag} {fa.get('id')}: {text[:200]}")
                if flag != "warning":
                    passed = False
            ok = ok and passed
            print(f"{f}: {'ok' if passed else 'FAILED'} ({folder}, {len(failed)} Schematron findings)")
    sys.exit(0 if ok else 1)

if __name__ == "__main__":
    main()
