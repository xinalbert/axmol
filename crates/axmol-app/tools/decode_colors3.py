import struct, json, re
SO='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
D=open(SO,'rb').read()
CSTR=(0x3933d8,0x3cfdb0)   # __TEXT,__cstring
def cstr(a):
    if not (CSTR[0]<=a<CSTR[1]): return None
    e=D.index(b'\0',a); return D[a:e].decode('ascii','replace')
def f32(u): return struct.unpack('<f',struct.pack('<I',u&0xffffffff))[0]
def fr(a): return struct.unpack_from('<f',D,a)[0]
b=json.load(open('evidence-bundle4.json'))
raw=None
for r in b['records']:
    res=r.get('result')
    if r.get('operation')=='native_function_disassemble' and isinstance(res,dict) and res.get('entry')=='0x11be04':
        raw=res['assembly'].splitlines(); break
ins=[]
for l in raw:
    m=re.match(r'\s*(0x[0-9a-f]+)\s+([0-9a-f]{8})\s+(.*)',l)
    if m: ins.append((int(m.group(1),16), m.group(3)))
print('instrs',len(ins))
# what store forms touch -0x20 / -0x18 ?
forms={}
for a,t in ins:
    for m in re.finditer(r'(st[ur]+)\s+([a-z]\d+(?:\.\w+)?),\s*\[x\d+, ( #-?0x[0-9a-f]+|x\d+.*?)\]',t.split(';')[0]):
        key=(m.group(1),m.group(2).split('.')[1] if '.' in m.group(2) else m.group(2)[0], m.group(3).strip())
        forms[key]=forms.get(key,0)+1
for k,v in sorted(forms.items(), key=lambda x:-x[1])[:14]: print(k,v)
