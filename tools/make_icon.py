"""生成 PDF 打开选择器的应用图标（仅构建时使用）。"""
from pathlib import Path
from PIL import Image, ImageDraw

SIZE = 256
out = Path(__file__).resolve().parent.parent / "src-tauri" / "icons" / "icon.ico"
out.parent.mkdir(parents=True, exist_ok=True)

img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
px = img.load()
for y in range(SIZE):
    t = y / (SIZE - 1)
    r = int(89 + (139 - 89) * t)
    g = int(104 + (92 - 104) * t)
    b = int(245 + (246 - 245) * t)
    for x in range(SIZE):
        px[x, y] = (r, g, b, 255)

mask = Image.new("L", (SIZE, SIZE), 0)
ImageDraw.Draw(mask).rounded_rectangle((8, 8, 248, 248), radius=58, fill=255)
bg = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
bg.paste(img, (0, 0), mask)

d = ImageDraw.Draw(bg)
# 文档主体
d.rounded_rectangle((76, 50, 180, 206), radius=14, fill=(255, 255, 255, 255))
# 折角
d.polygon([(148, 50), (180, 82), (148, 82)], fill=(226, 231, 255, 255))
# 文本行
for y, w in [(116, 68), (138, 60), (160, 48)]:
    d.rounded_rectangle((94, y, 94 + w, y + 7), radius=3, fill=(150, 161, 220, 255))
# 右下角小圆点
d.ellipse((170, 178, 206, 214), fill=(255, 107, 107, 255))
d.line((181, 196, 188, 203, 198, 189), fill=(255, 255, 255, 255), width=6, joint="curve")

bg.save(out, format="ICO", sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
print(out)
