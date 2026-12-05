"""用 Win32 GDI 截取指定标题的窗口（无需第三方依赖）。"""
import ctypes
import struct
import sys
import zlib
from ctypes import wintypes

title = sys.argv[1] if len(sys.argv) > 1 else "Crab"
out = sys.argv[2] if len(sys.argv) > 2 else r"D:\projects\crab\.tmp\crab-window.bmp"

user32 = ctypes.windll.user32
gdi32 = ctypes.windll.gdi32

hwnd = user32.FindWindowW(None, title)
if not hwnd:
    print("WINDOW_NOT_FOUND")
    sys.exit(1)

rect = wintypes.RECT()
user32.GetWindowRect(hwnd, ctypes.byref(rect))
w, h = rect.right - rect.left, rect.bottom - rect.top
print("window", w, h)

hdc = user32.GetWindowDC(hwnd)
mem = gdi32.CreateCompatibleDC(hdc)
bmp = gdi32.CreateCompatibleBitmap(hdc, w, h)
gdi32.SelectObject(mem, bmp)

# PW_RENDERFULLCONTENT = 2
ok = user32.PrintWindow(hwnd, mem, 2)
if not ok:
    gdi32.BitBlt(mem, 0, 0, w, h, hdc, 0, 0, 0x00CC0020)

class BITMAPINFOHEADER(ctypes.Structure):
    _fields_ = [("biSize", wintypes.DWORD), ("biWidth", wintypes.LONG), ("biHeight", wintypes.LONG),
                ("biPlanes", wintypes.WORD), ("biBitCount", wintypes.WORD), ("biCompression", wintypes.DWORD),
                ("biSizeImage", wintypes.DWORD), ("biXPelsPerMeter", wintypes.LONG),
                ("biYPelsPerMeter", wintypes.LONG), ("biClrUsed", wintypes.DWORD), ("biClrImportant", wintypes.DWORD)]

bi = BITMAPINFOHEADER()
bi.biSize = ctypes.sizeof(BITMAPINFOHEADER)
bi.biWidth = w
bi.biHeight = -h
bi.biPlanes = 1
bi.biBitCount = 32
bi.biCompression = 0
buf = ctypes.create_string_buffer(w * h * 4)
gdi32.GetDIBits(mem, bmp, 0, h, buf, ctypes.byref(bi), 0)

# 写 PNG（BGRA -> RGBA）
raw = bytearray()
pix = buf.raw
for y in range(h):
    raw.append(0)
    off = y * w * 4
    for x in range(w):
        b, g, r, a = pix[off + x * 4: off + x * 4 + 4]
        raw += bytes((r, g, b, 255 if a == 0 else a))

def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

png = b"\x89PNG\r\n\x1a\n"
png += chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
png += chunk(b"IDAT", zlib.compress(bytes(raw), 6))
png += chunk(b"IEND", b"")
with open(out, "wb") as f:
    f.write(png)

gdi32.DeleteObject(bmp)
gdi32.DeleteDC(mem)
user32.ReleaseDC(hwnd, hdc)
print("saved", out)
