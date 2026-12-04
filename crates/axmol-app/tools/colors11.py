import json,re,struct,csv
SO='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
data=open(SO,'rb').read()
def f32(a): return struct.unpack_from('<f',data,a)[0]
def bits(u): return struct.unpack('<f',struct.pack('<I',u&0xffffffff))[0]
b=json.load(open('evidence-bundle4.json'))
for r in b['records']:
    res=r.get('result')
    if r['operation']=='native_function_disassemble' and isinstance(res,dict) and res.get('entry')=='0x11be04':
        A=res['assembly']; break
ins=[]
for x in A.splitlines():
    m=re.match(r'\s*(0x[0-9a-f]+)\s+[0-9a-f]{8}\s+(.*)',x)
    if m: ins.append((int(m.group(1),16),m.group(2).split(';')[0].strip(),m.group(2)))
rows=list(csv.DictReader(open('named_colors.tsv'),delimiter='\t'))
miss={r['name']:int(r['name_site'],16) for r in rows if not all(r.get(c) not in (None,'') for c in ('red','green','blue'))}
pos={a:i for i,(a,c,f) in enumerate(ins)}
def simulate(site):
    xreg={}; vreg={}
    i=pos[site]
    for k in range(max(0,i-9000), i):
        a,c,f=ins[k]
        m=re.match(r'adrp (x\d+), (0x[0-9a-f]+)',c)
        if m: xreg[m.group(1)]=int(m.group(2),16)
        m=re.match(r'add (x\d+), (x\d+), #0x([0-9a-f]+)',c)
        if m and m.group(2) in xreg: xreg[m.group(1)]=xreg[m.group(2)]+int(m.group(3),16)
        m=re.match(r'(?:ldr|ldur) ([dq]\d+), \[(x\d+), #0x([0-9a-f]+)\]',c)
        if m and m.group(2) in xreg:
            off=xreg[m.group(2)]+int(m.group(3),16)
            n=4 if m.group(1)[0]=='q' else 2
            vreg[m.group(1)]=[bits(struct.unpack_from('<I',data,off+4*j)[0]) for j in range(n)]
        m=re.match(r'movi (v\d+)\.2s, #0x([0-9a-f]+), lsl #24',c)
        if m: vreg['d'+m.group(1)[1:]]=[0.0,bits(int(m.group(2),16)<<24)]
        m=re.match(r'fmov (d\d+), (x\d+)',c)
        if m and m.group(2) in xreg: vreg[m.group(1)]=[0.0,0.0]
        m=re.match(r'(?:stur|str) ([dq]\d+|wzr|w\d+), \[x19, #-0x([0-9a-f]+)\]',c)
        if m and m.group(1)!='wzr' and m.group(1) in vreg: pass
    return vreg
for nm in sorted(miss)[:6]:
    print('%-13s'%nm, {k:[round(x,5) for x in v] for k,v in sorted(simulate(miss[nm]).items()) if k in ('d8','d9','d10','d11','d12','d0')})
