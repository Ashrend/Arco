"""Redraw Arco's desktop assets. Run with Python and Pillow from any directory."""
from pathlib import Path
from math import cos, sin, pi
import sys
from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent
S = 12  # supersampling on a 24-unit icon grid


def tool(name):
    image = Image.new('RGBA', (24*S, 24*S))
    draw = ImageDraw.Draw(image)
    width = 1.65
    def stroke(*points):
        points = [(round(x*S), round(y*S)) for x,y in points]
        draw.line(points, fill='white', width=round(width*S), joint='curve')
        r = width*S/2
        for x,y in points:
            draw.ellipse((x-r,y-r,x+r,y+r), fill='white')
    def arc(x,y,rx,ry,start=0,end=360):
        stroke(*[(x+rx*cos(t*pi/180),y+ry*sin(t*pi/180)) for t in [start+(end-start)*i/48 for i in range(49)]])
    def box(x,y,w,h,r=1.5):
        draw.rounded_rectangle(tuple(round(v*S) for v in (x,y,x+w,y+h)),radius=round(r*S),outline='white',width=round(width*S))
    if name=='Save':
        stroke((4,4),(16,4),(20,8),(20,20),(4,20),(4,4)); box(7,4,8,6,1);box(7,13,10,7,1)
    elif name in ('Undo','Redo'):
        stroke((8,5),(3.5,9.5),(8,14));stroke((4,9.5),(13,9.5));arc(13,16,7,6.5,-90,0);stroke((20,16),(20,18))
        if name=='Redo': image=image.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
    elif name=='Watch':
        box(3.5,3,12,16);stroke((6.5,7),(12,7));stroke((6.5,10.5),(10,10.5));arc(17,16,4,4,10,285);stroke((18,11),(19,13.5),(21,11.5))
    elif name=='Folder':stroke((3.5,8),(3.5,5.5),(9,5.5),(11.5,8),(20.5,8),(20.5,18.5),(3.5,18.5),(3.5,8),(20.5,8))
    elif name=='Camera':box(2.5,6,13.5,12,2);stroke((16,10),(21,7),(21,17),(16,14))
    elif name=='Settings':
        for x,cy in [(5,9),(12,15),(19,8)]:
            stroke((x,4),(x,cy-2.5));stroke((x,cy+2.5),(x,20));arc(x,cy,2.4,2.4)
    elif name=='Timeline':
        stroke((5,3.5),(5,20.5));box(8,4,12,4);box(8,10,7,4);box(8,16,10,4)
    elif name=='Skin':
        stroke((4,14),(14,4),(20,10),(10,20),(4,20),(4,14));stroke((11.5,6.5),(17.5,12.5));stroke((4,14),(10,20))
    elif name=='Grid':box(3,3,18,18,3);stroke((9.5,4),(9.5,20));stroke((15,4),(15,20));stroke((4,10),(20,10));stroke((4,15.5),(20,15.5))
    elif name=='Volume':stroke((3,9),(7,9),(12,5),(12,19),(7,15),(3,15),(3,9));arc(12,12,4.5,5,-52,52);arc(12,12,8.5,9,-52,52)
    elif name=='Hotkeys':
        box(2,5,20,14,2.5)
        for y in (9,12):
            for x in (6,10,14,18):stroke((x,y),(x+.3,y))
        stroke((8,15.5),(16,15.5))
    elif name=='Check':stroke((12,3),(20,6),(19,14),(16,18),(12,21),(8,18),(5,14),(4,6),(12,3));stroke((8.5,11.5),(11,14),(15.5,9.5))
    elif name=='Power':stroke((12,3),(12,11));arc(12,12,8.2,8.2,-58,238)
    elif name=='Refresh':arc(12,12,8,8,-32,288);stroke((16.5,3),(16.5,7.5),(12,7.5))
    elif name=='Swap':stroke((3.5,8),(20,8),(16,4));stroke((20.5,16),(4,16),(8,20))
    elif name=='Songlist':
        # Classic music-list glyph: clean bars + crisp eighth note with generous clearance.
        stroke((3.5,5.0),(19.5,5.0))
        stroke((3.5,9.4),(14.2,9.4))
        stroke((3.5,13.8),(11.2,13.8))
        stroke((3.5,18.2),(9.2,18.2))
        arc(14.0,18.4,2.3,2.0,0,360)
        stroke((16.3,18.2),(16.3,10.6),(20.5,12.0))
    elif name=='Spectrum':
        for x, half in zip((4, 8, 12, 16, 20), (3, 5, 8, 5, 3)):
            stroke((x, 12-half), (x, 12+half))
    elif name in ('ToastSuccess', 'ToastError', 'ToastInfo'):
        arc(12, 12, 8.5, 8.5)
        if name=='ToastSuccess':
            stroke((7.8, 12), (10.6, 14.8), (16.3, 9.2))
        elif name=='ToastError':
            stroke((9, 9), (15, 15));stroke((15, 9), (9, 15))
        else:
            stroke((12, 8), (12, 8.1));stroke((12, 11.5), (12, 16))
    elif name=='ToastWarning':
        stroke((10.7, 4.5), (11.3, 3.8), (12, 3.6), (12.7, 3.8), (13.3, 4.5),
               (21, 17.6), (21.2, 18.6), (20.7, 19.5), (19.7, 20),
               (4.3, 20), (3.3, 19.5), (2.8, 18.6), (3, 17.6), (10.7, 4.5))
        stroke((12, 9), (12, 13.3));stroke((12, 16.5), (12, 16.6))
    elif name=='ExternalTools':
        box(3,8,18,12,2)
        stroke((8,8),(8,5),(16,5),(16,8))
        stroke((3,13),(21,13))
        box(10,12,4,3,.8)
    elif name=='Agent':
        # Clean dual-sparkle AI / MCP glyph using smooth quadratic Bezier four-point stars.
        def sparkle(cx, cy, r, pull=0.18):
            pts = []
            tips = [(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)]
            for i in range(4):
                p0 = tips[i]
                p2 = tips[(i + 1) % 4]
                ctrl = (cx + (p0[0] + p2[0] - 2*cx) * pull, cy + (p0[1] + p2[1] - 2*cy) * pull)
                for step in range(20):
                    t = step / 20.0
                    u = 1.0 - t
                    x = u*u*p0[0] + 2*u*t*ctrl[0] + t*t*p2[0]
                    y = u*u*p0[1] + 2*u*t*ctrl[1] + t*t*p2[1]
                    pts.append((x, y))
            pts.append(tips[0])
            stroke(*pts)
        sparkle(10.0, 13.0, 7.2, pull=0.15)
        sparkle(18.0, 5.8, 3.2, pull=0.22)
    elif name=='RadialMenu':
        arc(12, 12, 9, 9)
        arc(12, 12, 3.2, 3.2)
        for dx, dy in ((0, -1), (1, 0), (0, 1), (-1, 0)):
            stroke((12 + 3.2*dx, 12 + 3.2*dy), (12 + 9*dx, 12 + 9*dy))
    return image.resize((96,96),Image.Resampling.LANCZOS)


NAMES = ('Save Undo Redo Watch Folder Camera Settings Timeline Skin Grid Volume Hotkeys '
         'Check Power Refresh Swap Songlist Agent Spectrum ToastSuccess ToastError ToastWarning ToastInfo ExternalTools RadialMenu').split()
sheet=Image.new('RGBA',(96*len(NAMES),96))
for i,name in enumerate(NAMES):sheet.paste(tool(name),(96*i,0))
sheet.save(OUT/'commands.png')

def application_icon():
    size = 1024
    scale = size // 128
    center = (size - 1) / 2
    pink = '#FF8AC4'
    image = Image.new('RGBA', (size, size))
    draw = ImageDraw.Draw(image)

    def pixels(points):
        return [(round(center + x * scale), round(center + y * scale)) for x, y in points]

    inset = 4 * scale
    draw.rounded_rectangle(
        (inset, inset, size - 1 - inset, size - 1 - inset),
        radius=25 * scale,
        fill=pink,
    )

    star = (
        (0, -46), (15, -15), (46, 0), (15, 15),
        (0, 46), (-15, 15), (-46, 0), (-15, -15),
    )
    diamond = ((0, -10), (10, 0), (0, 10), (-10, 0))
    draw.polygon(pixels(star), fill='white')
    draw.polygon(pixels(diamond), fill=pink)
    return image


if '--commands-only' not in sys.argv:
    icon = application_icon()
    icon.resize((256, 256), Image.Resampling.LANCZOS).save(OUT / 'arco.png')
    ico_sizes = (16, 20, 24, 32, 40, 48, 64, 128, 256)
    icon.save(OUT / 'arco.ico', sizes=[(size, size) for size in ico_sizes])
    icon.save(OUT / 'arco.icns')
