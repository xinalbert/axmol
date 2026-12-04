import struct, zlib, sys, collections
def decode(p):
    b=open(p,'rb').read(); i=8; raw=b''; ihdr=None
    while i<len(b):
        ln=struct.unpack('>I',b[i:i+4])[0]; typ=b[i+4:i+8]; d=b[i+8:i+8+ln]; i+=12+ln
        if typ==b'IHDR': ihdr=d
        elif typ==b'IDAT': raw+=d
        elif typ==b'IEND': break
    w,h=struct.unpack('>II',ihdr[:8]); stride=w*4
    raw=zlib.decompress(raw); out=bytearray(h*stride); prev=bytearray(stride); pos=0
    for y in range(h):
        ft=raw[pos]; pos+=1; row=bytearray(raw[pos:pos+stride]); pos+=stride
        if ft==1:
            for k in range(4,stride): row[k]=(row[k]+row[k-4])&0xff
        elif ft==2:
            for k in range(stride): row[k]=(row[k]+prev[k])&0xff
        elif ft==3:
            for k in range(stride):
                a=row[k-4] if k>=4 else 0; row[k]=(row[k]+((a+prev[k])>>1))&0xff
        elif ft==4:
            for k in range(stride):
                a=row[k-4] if k>=4 else 0; c=prev[k-4] if k>=4 else 0; bb=prev[k]
                pp=a+bb-c; pa,pb,pc=abs(pp-a),abs(pp-bb),abs(pp-c)
                pr=a if (pa<=pb and pa<=pc) else (bb if pb<=pc else c)
                row[k]=(row[k]+pr)&0xff
        out[y*stride:(y+1)*stride]=row; prev=row
    return w,h,stride,out
for p in (sys.argv[1:] if __name__ == "__main__" else []):
    w, h, stride, out = decode(p)
    c = collections.Counter()
    n = 0
    for y in range(30, h - 30):
        for x in range(700, w - 30):
            q = y * stride + x * 4
            m = max(out[q], out[q + 1], out[q + 2])
            if m >= 40:
                n += 1
                mn = min(out[q], out[q + 1], out[q + 2])
                c['gray' if m - mn < 25 else ('red' if out[q] >= out[q + 1] and out[q] >= out[q + 2]
                                              else ('green' if out[q + 1] >= out[q + 2] else 'blue'))] += 1
    print(f"{p:28s} bright={n:8d} {dict(c)}")
