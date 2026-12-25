"""Check eight saved OCR formats against one generated 300 DPI receipt after cargo all."""

import csv
import hashlib
from html.parser import HTMLParser
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from xml.etree import ElementTree

from docx import Document
from PIL import Image, ImageDraw, ImageFont

CLI = Path(__file__).resolve().parents[2] / "target/debug/quirehut-cli"
LINES = [
    "Delivery receipt", "Order number 48213", "Please check the total before paying",
    "Paper boxes 14", "Office folders 26", "Total 186.40", "Keep this copy for your records",
    "Thank you for your order",
]


class Body(HTMLParser):
    def __init__(self):
        super().__init__()
        self.inside = False
        self.words = []

    def handle_starttag(self, tag, attrs):
        if tag == "body":
            self.inside = True

    def handle_endtag(self, tag):
        if tag == "body":
            self.inside = False

    def handle_data(self, text):
        if self.inside:
            self.words.extend(text.split())


def check(folder, font):
    source = folder / "order.png"
    page = Image.new("L", (1400, 1300), 245)
    draw = ImageDraw.Draw(page)
    for i, line in enumerate(LINES):
        draw.text((90, 90 + 120 * i), line, fill=12, font=font)
    page.save(source, dpi=(300, 300))
    before = hashlib.sha256(source.read_bytes()).digest()
    expected = " ".join(LINES).split()
    boxes = []
    for kind in ("text", "tsv", "json", "hocr", "html", "markdown", "docx", "pdf"):
        out = folder / kind
        subprocess.run([CLI, "recognise", source, "--to", kind, "-o", out],
                       cwd=folder, check=True, timeout=90, capture_output=True)
        assert hashlib.sha256(source.read_bytes()).digest() == before
        saved, = out.iterdir()
        if kind == "tsv":
            with saved.open(encoding="utf-8", newline="") as stream:
                records = list(csv.DictReader(stream, delimiter="\t"))
            rows = [r for r in records if r["level"] == "5"]
            lines = [r for r in records if r["level"] == "4"]
            assert len(lines) == len(LINES)
            words = [r["text"] for r in rows]
            boxes = [tuple(int(r[k]) for k in ("left", "top", "width", "height")) for r in rows]
            for x, y, w, h in boxes:
                assert 0 < w <= page.width - x and 0 < h <= page.height - y and x >= 0 and y >= 0
                assert page.crop((x, y, x + w, y + h)).getextrema()[0] < 128
        elif kind == "json":
            info, = json.loads(saved.read_bytes())["pages"]
            assert (info["width"], info["height"]) == (336, 312)
            words = [r["text"] for r in info["words"]]
            for row, box in zip(info["words"], boxes, strict=True):
                # Selection spans the line height, while raw TSV and hOCR bound the ink.
                line = lines[row["line"] - 1]
                target = (box[0], int(line["top"]), box[2], int(line["height"]))
                assert tuple(round(row["area"][k] * 300 / 72) for k in "xywh") == target
        elif kind == "hocr":
            nodes = ElementTree.parse(saved).findall(".//*[@class='ocrx_word']")
            words = ["".join(n.itertext()).strip() for n in nodes]
            for node, (x, y, w, h) in zip(nodes, boxes, strict=True):
                match = re.search(r"bbox (\d+) (\d+) (\d+) (\d+)", node.attrib["title"])
                assert match and tuple(map(int, match.groups())) == (x, y, x + w, y + h)
        elif kind == "html":
            body = Body()
            body.feed(saved.read_text(encoding="utf-8"))
            words = body.words
        elif kind == "docx":
            words = " ".join(p.text for p in Document(saved).paragraphs).split()
        elif kind == "pdf":
            subprocess.run(["qpdf", "--check", saved], check=True, capture_output=True)
            words = subprocess.check_output(["pdftotext", saved, "-"], text=True).split()
        else:
            words = saved.read_text(encoding="utf-8").split()
        assert words == expected, (kind, words, expected)
        print(kind, len(words), "words matched in", saved.stat().st_size, "bytes")


def check_density(folder, font):
    # The long page renders at 200 DPI to keep its longer edge at 12,000 pixels.
    for width, ext in [(12000, "pdf"), (1400, "png")]:
        page = Image.new("RGB", (width, 420), "white")
        draw = ImageDraw.Draw(page)
        for i in range(3):
            draw.text((90, 50 + 110 * i), LINES[i], fill="black", font=font)
        source = folder / ("density." + ext)
        page.save(source, dpi=(200, 200), resolution=200)
        before = hashlib.sha256(source.read_bytes()).digest()
        out = folder / ("density-" + ext)
        subprocess.run([CLI, "recognise", source, "--to", "hocr", "--as-it-is", "-o", out],
                       cwd=folder, check=True, timeout=90, capture_output=True)
        assert hashlib.sha256(source.read_bytes()).digest() == before
        saved, = out.iterdir()
        report = ElementTree.parse(saved)
        info = report.find(".//*[@class='ocr_page']").attrib["title"]
        assert "scan_res 200 200" in info, (ext, info)
        assert "48213" in "".join(report.getroot().itertext())
        print(ext, info)


if __name__ == "__main__":
    if not __debug__ or len(sys.argv) != 2:
        raise SystemExit("Run python3 tests/fixtures/check_ocr.py <path to Arial.ttf> with assertions enabled")
    with tempfile.TemporaryDirectory() as work:
        font = ImageFont.truetype(sys.argv[1], 48)
        check(Path(work), font)
        check_density(Path(work), font)
