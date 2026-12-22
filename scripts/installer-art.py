"""Regenerate the bundled installer artwork with Pillow. Run from the repository root."""
from math import sin, cos, pi
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

shell = Path('apps/desktop/src-tauri')
out = shell / 'artwork'
icon = Image.open(shell / 'icons/icon.png').convert('RGBA')
scale = 4


def landscape(w, h):
    image = Image.new('RGB', (w * scale, h * scale))
    draw = ImageDraw.Draw(image)
    for y in range(h * scale):
        t = y / (h * scale)
        draw.line((0, y, w * scale, y), tuple(round(a + t * (b - a))
                  for a, b in zip((249, 250, 239), (183, 227, 208))))
    sun = .83*w, .70*h
    r = min(w, h)*.105
    draw.ellipse(tuple(round(a*scale) for a in
                 (sun[0]-r, sun[1]-r, sun[0]+r, sun[1]+r)), '#ffda91')
    for i, color in enumerate(['#a1cfb5', '#67ad91', '#308772', '#105944']):
        ridge = [(x, scale*h*(.76+.072*i+.067*sin(5*x/(w*scale)+i*2)
                  +.016*cos(14*x/(w*scale)+i))) for x in range(w*scale)]
        draw.polygon(ridge + [(w*scale, h*scale), (0, h*scale)], color)
    return image


def fern(image, x, y, size, direction, color):
    draw = ImageDraw.Draw(image)
    def point(t, offset=0):
        return (scale*(x+direction*size*(.6*t*t+offset)), scale*(y-size*t))
    draw.line([point(i/100) for i in range(101)], color, max(2, round(size*.014*scale)))
    for i in range(10):
        t = .1 + .085*i
        for side in (-1, 1):
            length = (.24-.15*t)*side
            leaf = []
            for sign in (-1, 1):
                for j in range(31):
                    u = j/30 if sign == -1 else 1-j/30
                    leaf.append(point(t+.095*u+sign*.032*sin(pi*u), length*u))
            draw.polygon(leaf, color)


def label(image, y, text, size, style, color):
    font = ImageFont.truetype(f'assets/fonts/Liberation{style}.ttf', size*scale)
    ImageDraw.Draw(image).text((image.width//2, y*scale), text, color, font, anchor='mm')


def logo(image, x, y, size):
    tile = icon.resize((size*scale, size*scale), Image.Resampling.LANCZOS)
    image.paste(tile, (x*scale, y*scale), tile)


def save(image, name):
    image.resize((image.width//scale, image.height//scale), Image.Resampling.LANCZOS).save(out/name)


mac = landscape(660, 400)
fern(mac, 5, 415, 173, 1, '#14604c')
fern(mac, 647, 409, 109, -1, '#093f35')
label(mac, 58, 'FolioFern Studio', 38, 'Serif-Bold', '#103f33')
label(mac, 102, 'Drag FolioFern Studio to Applications to install.', 17, 'Sans-Regular', '#245747')
draw = ImageDraw.Draw(mac)
draw.line([(x*scale, y*scale) for x, y in [(283,199),(377,199),(360,182),(377,199),(360,216)]],
          '#12664e', 4*scale, joint='curve')
save(mac, 'dmg.png')

side = landscape(164, 314)
fern(side, 0, 330, 133, 1, '#125840')
logo(side, 39, 38, 86)
label(side, 143, 'FolioFern', 25, 'Serif-Bold', '#103f33')
label(side, 167, 'S T U D I O', 11, 'Sans-Bold', '#245747')
save(side, 'sidebar.bmp')
header = Image.new('RGB', (150*scale, 57*scale), 'white')
logo(header, 95, 4, 49)
save(header, 'header.bmp')
