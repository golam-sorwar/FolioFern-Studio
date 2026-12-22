"""A made-up ledger over two pages: codes, long numbers, amounts, and a printed total that is wrong."""
import sys

X, WIDE = [77.6, 157.6, 237.6, 367.6, 457.6, 517.6], 18
rows, total = [["Account", "Date", "Reference", "Amount", "Share"]], 0
for i in range(60):
    amount = round(17.5 * (i + 1) * 7.31, 2)
    total += amount
    rows.append([f"{i * 37:06d}", f"{i % 28 + 1:02d}/03/2024", str(9007199254740993 + i), f"€{amount:,.2f}", f"{i % 9 + 1}.5%"])
rows.append(["Total", "", "", f"€{total + 10:,.2f}", ""])


def page(part):
    out, top = ["0.5 w"], 765
    for x in X:
        out.append(f"{x} {top} m {x} {top - WIDE * len(part)} l S")
    for n in range(len(part) + 1):
        out.append(f"{X[0]} {top - WIDE * n} m {X[-1]} {top - WIDE * n} l S")
    for n, row in enumerate(part):
        for c, text in enumerate(row):
            # Every letter of this font is 0.6 wide, so numbers are easy to set to the right.
            x = X[c + 1] - 6 - 6 * len(text) if c > 2 else X[c] + 6
            bold = "B" if row[0] == "Account" else "F"
            shown = text.encode("cp1252").hex()
            out.append(f"BT /{bold} 10 Tf {x:.2f} {top - WIDE * n - 13} Td <{shown}> Tj ET")
    return "\n".join(out).encode()


objects = [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[5 0 R 7 0 R]/Count 2>>"]
objects += [f"<</Type/Font/Subtype/Type1/BaseFont/{n}/Encoding/WinAnsiEncoding>>".encode() for n in ("Courier", "Courier-Bold")]
for i, part in enumerate((rows[:39], [rows[0]] + rows[39:])):
    body = page(part)
    objects.append(
        f"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents {6 + 2 * i} 0 R/Resources<</Font<</F 3 0 R/B 4 0 R>>>>>>".encode()
    )
    objects.append(b"<</Length %d>>stream\n%s\nendstream" % (len(body), body))
pdf, places = b"%PDF-1.7\n", []
for n, o in enumerate(objects, 1):
    places.append(len(pdf))
    pdf += b"%d 0 obj\n%s\nendobj\n" % (n, o)
start = len(pdf)
pdf += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1) + b"".join(b"%010d 00000 n \n" % p for p in places)
pdf += b"trailer<</Size %d/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, start)
open(sys.argv[1], "wb").write(pdf)
