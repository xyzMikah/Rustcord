"""Draws Rustcord's RC logo, after Vencord's VC: python make-logo.py logo.png icon.ico"""
import math, random, sys
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont
out_png, out_ico = sys.argv[1], sys.argv[2]
N = 1024
OUTLINE = (27, 17, 19, 255)
def letter(ch, size, fill, stroke, angle, speckle=False):
    font = ImageFont.truetype("C:/Windows/Fonts/seguibl.ttf", size)
    img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.text((N//2, N//2), ch, font=font, fill=fill, anchor="mm", stroke_width=stroke, stroke_fill=OUTLINE)
    if speckle:
        # Rust flecks inside the letter's face, like the sprinkles on Vencord's C.
        face = Image.new("L", (N, N), 0)
        ImageDraw.Draw(face).text((N//2, N//2), ch, font=font, fill=255, anchor="mm")
        flecks = Image.new("RGBA", (N, N), (0, 0, 0, 0))
        fd = ImageDraw.Draw(flecks)
        rnd = random.Random(7)
        for _ in range(38):
            x, y = rnd.randint(200, 820), rnd.randint(200, 820)
            l, a = rnd.randint(26, 44), rnd.random() * 3.14
            dx, dy = math.cos(a) * l / 2, math.sin(a) * l / 2
            colour = rnd.choice([(244, 170, 120, 255), (226, 120, 60, 255), (255, 226, 200, 255)])
            fd.line((x - dx, y - dy, x + dx, y + dy), fill=colour, width=16)
            fd.ellipse((x - dx - 8, y - dy - 8, x - dx + 8, y - dy + 8), fill=colour)
            fd.ellipse((x + dx - 8, y + dy - 8, x + dx + 8, y + dy + 8), fill=colour)
        shrunk = face.filter(ImageFilter.MinFilter(41))
        flecks.putalpha(ImageChops.multiply(flecks.getchannel("A"), shrunk))
        img = Image.alpha_composite(img, flecks)
    return img.rotate(angle, resample=Image.BICUBIC)
canvas = Image.new("RGBA", (N, N), (0, 0, 0, 0))
r = letter("R", 620, (250, 246, 247, 255), 40, 10)
c = letter("C", 600, (196, 46, 56, 255), 40, -8, speckle=True)
canvas.alpha_composite(r, (-170, -120))
canvas.alpha_composite(c, (150, 120))
box = canvas.getbbox()
canvas = canvas.crop(box)
side = max(canvas.size)
square = Image.new("RGBA", (side, side), (0, 0, 0, 0))
square.alpha_composite(canvas, ((side - canvas.size[0]) // 2, (side - canvas.size[1]) // 2))
square.resize((256, 256), Image.LANCZOS).save(out_png)
square.resize((256, 256), Image.LANCZOS).save(out_ico, sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
