"""从 Windows PE 文件中提取内嵌图标（优先 256px PNG 资源）。"""
import struct
import sys
from pathlib import Path

import pefile

exe = sys.argv[1]
outdir = Path(sys.argv[2])
outdir.mkdir(parents=True, exist_ok=True)

pe = pefile.PE(exe, fast_load=True)
pe.parse_data_directories(directories=[pefile.DIRECTORY_ENTRY['IMAGE_DIRECTORY_ENTRY_RESOURCE']])

groups = {}
icons = {}
if hasattr(pe, 'DIRECTORY_ENTRY_RESOURCE'):
    for entry in pe.DIRECTORY_ENTRY_RESOURCE.entries:
        if entry.id != 14 and entry.id != 3:
            continue
        for sub in getattr(entry, 'directory', type('x', (), {'entries': []})).entries:
            data = sub.directory.entries[0].data.struct
            blob = pe.get_data(data.OffsetToData, data.Size)
            if entry.id == 14:
                groups[sub.id] = blob
            else:
                icons[sub.id] = blob

best = None
for gid, blob in groups.items():
    count = struct.unpack_from('<H', blob, 4)[0]
    for i in range(count):
        w, h, colors, res, planes, bits, size, rid = struct.unpack_from('<BBBBHHIH', blob, 6 + i * 14)
        width = w or 256
        cand = icons.get(rid)
        if cand and (best is None or width > best[0]):
            best = (width, cand, rid)

if not best:
    print('NO_ICON')
    sys.exit(1)

width, data, rid = best
print(f'picked {width}px resource id={rid} bytes={len(data)} png={data[:8] == b"\x89PNG\r\n\x1a\n"}')
if data[:8] == b'\x89PNG\r\n\x1a\n':
    path = outdir / f'squid-icon-{width}.png'
    path.write_bytes(data)
    print(path)
else:
    # 保存为 ico 以便后续转换
    header = struct.pack('<HHH', 0, 1, 1)
    entry = struct.pack('<BBBBHHII', 0 if width >= 256 else width, 0 if width >= 256 else width, 0, 0, 1, 32, len(data), 22)
    path = outdir / 'squid-icon.ico'
    path.write_bytes(header + entry + data)
    print(path)
