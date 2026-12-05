"""生成一个简洁的 Crab 应用图标源图（1024x1024 PNG，无第三方依赖）。"""
import math
import struct
import zlib
from pathlib import Path

W = H = 1024
BG = (223, 107, 60, 255)      # Looseleaf marker 橙
INK = (42, 36, 32, 255)       # 墨色
PAPER = (248, 245, 238, 255)  # 纸白

def chunk(kind, data):
    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data) & 0xffffffff)

rows = bytearray()
for y in range(H):
    rows.append(0)
    for x in range(W):
        dx, dy = x - 512.0, y - 512.0
        r = math.hypot(dx, dy)
        angle = math.degrees(math.atan2(dy, dx))
        c = BG
        # 手绘感的墨色圆环，右上留缺口模拟蟹钳
        if 268 < r < 340 and not (-48 < angle < 28):
            c = INK
        # 环内的纸色 "C"
        if 170 < r < 222 and not (-58 < angle < 58):
            c = PAPER
        # 两个小钳点
        if math.hypot(x - 690, y - 350) < 44 or math.hypot(x - 706, y - 400) < 30:
            c = INK
        rows.extend(c)

png = b'\x89PNG\r\n\x1a\n'
png += chunk(b'IHDR', struct.pack('>IIBBBBB', W, H, 8, 6, 0, 0, 0))
png += chunk(b'IDAT', zlib.compress(bytes(rows), 9))
png += chunk(b'IEND', b'')

out = Path(__file__).resolve().parent.parent / '.tmp' / 'crab-icon.png'
out.parent.mkdir(exist_ok=True)
out.write_bytes(png)
print(out)
