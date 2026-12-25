"""Creates every synthetic test file. Usage: python3 make.py <folder>. Nothing here comes from a real document."""
import sys, pathlib, numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont
out = pathlib.Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
rng = np.random.default_rng(7)

def ridge(w, base, amp, seed):
    r = np.random.default_rng(seed); x = np.arange(w); y = np.zeros(w)
    for k in range(1, 9): y += np.sin(x / w * 6.28 * k * 0.8 + r.uniform(0, 6)) * amp / k
    return base + y
def landscape(w, h):
    y = np.linspace(0, 1, h)[:, None]; sky = np.stack([236 - 90 * (1 - y), 214 - 40 * (1 - y), 190 + 30 * (1 - y)], -1); img = np.repeat(sky, w, 1).astype(np.float32)
    yy, xx = np.mgrid[0:h, 0:w]; sun = np.exp(-(((xx - w * .68) ** 2 + (yy - h * .36) ** 2) / (h * .16) ** 2)); img += sun[..., None] * np.array([50, 40, 10])
    for i, (b, a, c) in enumerate([(.50, .05, (150, 172, 178)), (.58, .06, (104, 138, 138)), (.68, .05, (62, 104, 92)), (.80, .04, (32, 70, 56))]):
        m = yy > ridge(w, b * h, a * h, i + 3)[None, :]; shade = 1 - .25 * np.clip((yy / h - b) * 3, 0, 1); img[m] = (np.array(c)[None, None] * shade[..., None])[m]
    img += np.random.default_rng(1).normal(0, 3.5, (h, w, 1)); return Image.fromarray(np.clip(img, 0, 255).astype(np.uint8))
def font(n, bold=False):
    try: return ImageFont.truetype('/usr/share/fonts/truetype/liberation/LiberationSans-%s.ttf' % ('Bold' if bold else 'Regular'), n)
    except OSError: return ImageFont.load_default(n)

photo = landscape(4000, 3000); exif = Image.Exif(); exif[0x010F] = 'Example Camera'; exif[0x013B] = 'Synthetic Person'; exif.get_ifd(0x8825).update({1: 'N', 2: (53.0, 20.0, 0.0), 3: 'W', 4: (6.0, 15.0, 0.0)})
photo.save(out / 'hills.jpg', quality=93, exif=exif, dpi=(300, 300))
landscape(1500, 1000).save(out / 'valley.png'); landscape(1200, 1600).save(out / 'tall.webp', quality=90)
face = Image.new('RGB', (1400, 1800), (214, 224, 228)); d = ImageDraw.Draw(face); d.ellipse((250, 1250, 1150, 2400), fill=(40, 84, 110)); d.ellipse((430, 380, 970, 1120), fill=(222, 178, 150)); d.pieslice((410, 330, 990, 900), 180, 360, fill=(70, 48, 38)); d.ellipse((560, 700, 610, 750), fill=(40, 30, 30)); d.ellipse((790, 700, 840, 750), fill=(40, 30, 30)); d.arc((600, 830, 800, 960), 20, 160, fill=(150, 70, 70), width=14)
face.filter(ImageFilter.GaussianBlur(2)).save(out / 'portrait.jpg', quality=95)
logo = Image.new('RGBA', (600, 600)); d = ImageDraw.Draw(logo); d.ellipse((40, 40, 560, 560), fill=(17, 100, 73, 255)); d.polygon([(300, 130), (440, 440), (160, 440)], fill=(255, 255, 255, 160)); logo.save(out / 'mark.png')
# A head with loose hair before a green wall that is lit from the left, and the same over a plain colour.
y, x = np.mgrid[0:1800, 0:1400] / 2.0; r = np.hypot(x - 350, y - 400); turn = np.arctan2(y - 400, x - 350)
hair = np.clip(np.cos(turn * 70 + np.sin(r / 25)), 0, 1) ** 3 * np.clip((300 - r) / 110, 0, 1) * .85
whole = np.clip(np.maximum.reduce([hair, 200 - r, 260 - np.hypot(x - 350, y - 900)]), 0, 1)[..., None]
skin = np.where((np.hypot(x - 350, y - 420) < 150)[..., None], (222, 178, 150), np.where((y > 640)[..., None], (150, 40, 60), (70, 48, 38)))
for name, wall in ('wall', np.array((46, 176, 72)) * (1 - .3 * x[..., None] / 700)), ('wall-true', np.array((20, 30, 60.))): Image.fromarray((skin * whole + wall * (1 - whole)).round().astype(np.uint8)).save(out / f'{name}.png')
scan = Image.new('L', (1654, 2339), 244); d = ImageDraw.Draw(scan); d.text((160, 180), 'Delivery receipt', 30, font(64, True))
for i, t in enumerate(['Received from: Harbour Supplies', 'Order number: 48213', 'Twelve boxes of paper, size A4', 'Four boxes of envelopes', 'Total due: 186.40 euro', 'Checked and signed at the front desk']): d.text((160, 330 + i * 80), t, 40, font(40))
Image.fromarray(np.clip(np.asarray(scan.rotate(.4, fillcolor=244)) + rng.normal(0, 5, (2339, 1654)), 0, 255).astype(np.uint8)).save(out / 'receipt.png', dpi=(200, 200))
# Two scanned pages: one with a word that is hard to read, one lying on its side.
worn = scan.copy(); d = ImageDraw.Draw(worn); d.text((160, 1500), 'Checked by Marguerite Oakes', 30, font(46)); worn.paste(worn.crop((380, 1490, 700, 1570)).filter(ImageFilter.GaussianBlur(4)), (380, 1490))
worn.save(out / 'scans.pdf', save_all=True, append_images=[scan.rotate(90, expand=True)], resolution=200)
# The receipt photographed at an angle on a table, with a shadow, and a three-page fax.
size, corners = (1500, 2000), [(250, 190), (1240, 280), (1370, 1830), (130, 1740)]
m = [r for (u, v), (x, y) in zip([(0, 0), (1654, 0), (1654, 2339), (0, 2339)], corners) for r in ([x, y, 1, 0, 0, 0, -u * x, -u * y], [0, 0, 0, x, y, 1, -v * x, -v * y])]
k = np.linalg.solve(np.array(m, float), np.array([0, 0, 1654, 0, 1654, 2339, 0, 2339], float))
sheet = scan.transform(size, Image.Transform.PERSPECTIVE, tuple(k), Image.Resampling.BICUBIC, fillcolor=62)
light = 1 - .42 * np.linspace(0, 1, size[0])[None, :] ** 1.5
Image.fromarray(np.clip(np.asarray(sheet)[..., None] * light[..., None] * np.array([1, .97, .9]) + rng.normal(0, 3, (size[1], size[0], 1)), 0, 255).astype(np.uint8)).save(out / 'page-photo.jpg', quality=90)
fax = [Image.new('1', (864, 1100), 1) for _ in range(3)]
for n, i in enumerate(fax): ImageDraw.Draw(i).text((80, 90), f'Fax page {n + 1}', 0, font(48))
fax[0].save(out / 'fax.tif', save_all=True, append_images=fax[1:], compression='group4', dpi=(100, 100))
(out / 'broken.jpg').write_bytes((out / 'portrait.jpg').read_bytes()[:900]); (out / 'broken.pdf').write_bytes(b'%PDF-1.7\nnot really')

class Pdf:
    """Small writer, independent from the application's own."""
    def __init__(s): s.o = []
    def add(s, b): s.o.append(b if isinstance(b, bytes) else b.encode('latin-1')); return len(s.o)
    def stream(s, d, extra=''): d = d if isinstance(d, bytes) else d.encode('latin-1'); return s.add(f'<</Length {len(d)}{extra}>>stream\n'.encode() + d + b'\nendstream')
    def save(s, p, root, info=0):
        b, at = b'%PDF-1.7\n%\xe2\xe3\xcf\xd3\n', []
        for i, o in enumerate(s.o): at.append(len(b)); b += f'{i + 1} 0 obj\n'.encode() + o + b'\nendobj\n'
        x = len(b); b += f'xref\n0 {len(at) + 1}\n0000000000 65535 f \n'.encode() + b''.join(b'%010d 00000 n \n' % a for a in at) + f'trailer<</Size {len(at) + 1}/Root {root} 0 R{f"/Info {info} 0 R" if info else ""}>>\nstartxref\n{x}\n%%EOF\n'.encode(); p.write_bytes(b)
def report(path, changed=False):
    p = Pdf(); reg = p.add('<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>'); bold = p.add('<</Type/Font/Subtype/Type1/BaseFont/Helvetica-Bold/Encoding/WinAnsiEncoding>>')
    import io; j = io.BytesIO(); landscape(1600, 700).save(j, 'JPEG', quality=92); im = p.stream(j.getvalue(), '/Type/XObject/Subtype/Image/Width 1600/Height 700/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode')
    t = lambda f, s, x, y, v, c='0.1 0.16 0.14': f'BT {c} rg /{f} {s} Tf {x} {y} Td ({v}) Tj ET\n'
    para = lambda y, ls: ''.join(t('R', 11, 64, y - i * 17, l) for i, l in enumerate(ls)); pages = []
    body = ['The valley survey covered twelve sites between March and September.', 'Teams counted plants, measured rainfall and recorded water levels.' if not changed else 'Teams counted plants, measured rainfall and tested the soil.', 'Results were checked twice before they were added to this report.']
    c1 = 'q 467 0 0 204 64 520 cm /Im Do Q\n' + t('B', 28, 64, 760, 'Valley Survey') + t('R', 13, 64, 738, 'Annual report for the walking routes', '0.35 0.45 0.41') + t('B', 15, 64, 480, 'Summary') + para(456, body) + t('B', 15, 64, 380, 'What we found') + para(356, ['Fern cover grew on the northern slopes for the third year running.', 'Paths near the river need repair before the next season.', 'Contact the survey office on 01 555 0100 for the full data.'])
    rows = [('Site', 'Plants', 'Rain (mm)'), ('North ridge', '412', '96'), ('River bend', '287', '121' if not changed else '134'), ('Old quarry', '165', '88'), ('East wood', '530', '102')]
    c2 = t('B', 20, 64, 760, 'Site measurements') + ''.join(''.join(t('B' if r == 0 else 'R', 11, 70 + i * 160, 715 - r * 26, v) for i, v in enumerate(row)) + f'0.75 G 0.6 w 64 {706 - r * 26} m 531 {706 - r * 26} l S\n' for r, row in enumerate(rows)) + t('B', 15, 64, 540, 'Method') + para(516, ['Each site was visited four times.', 'The same two people recorded every visit.'])
    contents = [c1, c2] + [t('B', 20, 64, 760, f'Appendix {n}') + para(720, [f'Notes for section {n}, line {k}.' for k in range(1, 12)]) for n in range(1, 5)]
    root = len(p.o) + len(contents) * 2 + 1; kids = []
    for c in contents: s = p.stream(c); kids.append(p.add(f'<</Type/Page/Parent {root} 0 R/MediaBox[0 0 595 842]/Contents {s} 0 R/Resources<</Font<</R {reg} 0 R/B {bold} 0 R>>/XObject<</Im {im} 0 R>>>>>>'))
    p.add(f'<</Type/Pages/Count {len(kids)}/Kids[{" ".join(f"{k} 0 R" for k in kids)}]>>'); a = len(p.o)
    p.add(f'<</First {a + 2} 0 R/Last {a + 3} 0 R/Count 2>>'); p.add(f'<</Title(Survey)/Parent {a + 1} 0 R/Next {a + 3} 0 R/Dest[{kids[0]} 0 R/Fit]>>'); p.add(f'<</Title(Appendices)/Parent {a + 1} 0 R/Prev {a + 2} 0 R/Dest[{kids[2]} 0 R/Fit]>>')
    p.save(path, p.add(f'<</Type/Catalog/Pages {root} 0 R/Outlines {a + 1} 0 R/Lang(en-IE)>>'), p.add('<</Title(Valley Survey)/Author(Survey team)>>'))
report(out / 'survey.pdf'); report(out / 'survey-revised.pdf', True)
p = Pdf(); f = p.add('<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>'); s = p.stream('BT /F 20 Tf 60 770 Td (Membership form) Tj ET BT /F 11 Tf 60 723 Td (Full name) Tj 0 -50 Td (Receive the newsletter) Tj ET')
p.add('<</Type/Pages/Count 1/Kids[4 0 R]>>'); p.add(f'<</Type/Page/Parent 3 0 R/MediaBox[0 0 595 842]/Contents {s} 0 R/Resources<</Font<</F 1 0 R>>>>/Annots[5 0 R 6 0 R]>>')
p.add('<</Type/Annot/Subtype/Widget/FT/Tx/T(name)/TU(Full name)/Rect[200 712 480 736]/F 4/P 4 0 R/DA(/F 11 Tf 0 g)/MK<</BC[0.5 0.6 0.55]>>>>')
p.add('<</Type/Annot/Subtype/Widget/FT/Btn/T(news)/TU(Newsletter)/Rect[200 664 218 682]/F 4/P 4 0 R/AS/Off/V/Off/MK<</BC[0.5 0.6 0.55]/CA(4)>>/AP<</N<</Yes 7 0 R/Off 8 0 R>>>>>>')
p.stream('0.07 0.39 0.29 RG 2 w 4 9 m 8 5 l 14 14 l S', '/Type/XObject/Subtype/Form/BBox[0 0 18 18]'); p.stream('', '/Type/XObject/Subtype/Form/BBox[0 0 18 18]')
p.save(out / 'form.pdf', p.add('<</Type/Catalog/Pages 3 0 R/AcroForm<</Fields[5 0 R 6 0 R]/DR<</Font<</F 1 0 R>>>>/DA(/F 11 Tf 0 g)>>>>'))
(out / 'notes.md').write_text('# Meeting notes\n\nThe group agreed **three** actions:\n\n- Repair the river path\n- Order new signs\n- Share the survey\n\n| Task | Owner |\n|---|---|\n| Signs | Workshop |\n')


# A scanned order and two placements of one photograph, with small searchable text and a link.
def mixed_order():
    import io
    p = Pdf()
    def jpeg(name, quality, colour):
        image = Image.open(out / name)
        buf = io.BytesIO()
        image.save(buf, 'JPEG', quality=quality)
        return p.stream(buf.getvalue(), f'/Type/XObject/Subtype/Image/Width {image.width}/Height {image.height}/ColorSpace/Device{colour}/BitsPerComponent 8/Filter/DCTDecode')
    receipt = jpeg('receipt.png', 80, 'Gray')
    hills = jpeg('hills.jpg', 78, 'RGB')
    font = p.add('<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>')
    content = p.stream('''q 258 0 0 365 30 380 cm /Receipt Do Q
q 256 0 0 192 306 520 cm /Photo Do Q
q 64 0 0 48 306 430 cm /Photo Do Q
BT /F 6 Tf 30 350 Td (Order 0048213   Total EUR 186.40) Tj ET
BT /F 12 Tf 30 770 Td (Delivery receipt) Tj ET''')
    link = p.add('<</Type/Annot/Subtype/Link/Rect[30 346 146 360]/A<</S/URI/URI(https://example.invalid/order)>>>>')
    pages = p.add('<</Type/Pages/Count 1/Kids[7 0 R]>>')
    p.add(f'<</Type/Page/Parent {pages} 0 R/MediaBox[0 0 595 842]/Contents {content} 0 R/Annots[{link} 0 R]/Resources<</Font<</F {font} 0 R>>/XObject<</Receipt {receipt} 0 R/Photo {hills} 0 R>>>>>>')
    p.save(out / 'mixed-order.pdf', p.add(f'<</Type/Catalog/Pages {pages} 0 R>>'))
mixed_order()
print('\n'.join(sorted(x.name for x in out.iterdir())))
