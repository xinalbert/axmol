import struct, zlib, sys, collections

path = sys.argv[1] if len(sys.argv) > 1 else 'shots/now.png'
b = open(path, 'rb').read()
assert b[:8] == b'\x89PNG\r\n\x1a\n', 'bad magic'

i = 8
ihdr = None
idat = bytearray()
while i < len(b):
    ln = struct.unpack('>I', b[i:i+4])[0]
    typ = b[i+4:i+8]
    data = b[i+8:i+8+ln]
    if typ == b'IHDR':
        ihdr = data
    elif typ == b'IDAT':
        idat += data
    elif typ == b'IEND':
        break
    i += 12 + ln

w, h = struct.unpack('>II', ihdr[0:8])
bd, ct = ihdr[8], ihdr[9]
print(f'PNG {w}x{h} bitdepth={bd} colortype={ct}')
assert ct == 6, 'expected RGBA'

raw = zlib.decompress(bytes(idat))
bpp = 4
stride = w * bpp
assert len(raw) >= h * (stride + 1), f'raw too short {len(raw)} need {h*(stride+1)}'

out = bytearray(h * stride)
prev = bytearray(stride)
pos = 0
for y in range(h):
    ft = raw[pos]; pos += 1
    row = bytearray(raw[pos:pos+stride]); pos += stride
    if ft == 1:
        for k in range(bpp, stride): row[k] = (row[k] + row[k-bpp]) & 0xff
    elif ft == 2:
        for k in range(stride): row[k] = (row[k] + prev[k]) & 0xff
    elif ft == 3:
        for k in range(stride):
            a = row[k-bpp] if k >= bpp else 0
            row[k] = (row[k] + ((a + prev[k]) >> 1)) & 0xff
    elif ft == 4:
        for k in range(stride):
            a = row[k-bpp] if k >= bpp else 0
            c = prev[k-bpp] if k >= bpp else 0
            bb = prev[k]
            p = a + bb - c
            pa, pb, pc = abs(p-a), abs(p-bb), abs(p-c)
            pr = a if (pa <= pb and pa <= pc) else (bb if pb <= pc else c)
            row[k] = (row[k] + pr) & 0xff
    out[y*stride:(y+1)*stride] = row
    prev = row

nonblack = sum(1 for k in range(0, len(out), 4)
               if out[k] > 4 or out[k+1] > 4 or out[k+2] > 4)
print(f'non-black pixels: {nonblack} / {w*h} ({100.0*nonblack/(w*h):.1f}%)')

cnt = collections.Counter()
for y in range(h):
    for x in range(w):
        p = y*stride + x*bpp
        r, g, bl = out[p], out[p+1], out[p+2]
        if r > 20 or g > 20 or bl > 20:
            cnt[(r//32, g//32, bl//32)] += 1
print('top colors (quantized):', cnt.most_common(10))
