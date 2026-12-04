import json,re,struct,csv
SO='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
data=open(SO,'rb').read()
def f32(a): return struct.unpack_from('<f',data,a)[0]
b=json.load(open('evidence-bundle4.json'))
for r in b['records']:
    res=r.get('result')
    if r['operation']=='native_function_disassemble' and isinstance(res,dict) and res.get('entry')=='0x11be04':
        A=res['assembly']; break
prog={}
for x in A.splitlines():
    m=re.match(r'\s*(0x[0-9a-f]+)\s+[0-9a-f]{8}\s+(.*)',x)
    if m: prog[int(m.group(1),16)]=m.group(2)
addrs=sorted(prog); idx={a:i for i,a in enumerate(addrs)}
rows=list(csv.DictReader(open('named_colors.tsv'),delimiter='\t'))
miss={r['name']:int(r['name_site'],16) for r in rows if not all(r.get(c) not in (None,'') for c in ('red','green','blue'))}
def decode(a,win=140):
    i=idx[a]; base={}; v={}
    for x in addrs[max(0,i-win):i]:
        c=prog[x]
        m=re.match(r'adrp (x\d+), (0x[0-9a-f]+)',c)
        if m: base[m.group(1)]=int(m.group(2),16)
        m=re.match(r'(?:ldr|ldur) ([dqs]\d+), \[(x\d+), #0x([0-9a-f]+)\]',c)
        if m and m.group(2) in base:
            off=base[m.group(2)]+int(m.group(3),16)
            n={'d':2,'q':4,'s':1}[m.group(1)[0]]
            v[m.group(1)]=[f32(off+4*k) for k in range(n)]
        m=re.match(r'mov (w\d+), #(0x[0-9a-f]+)',c)
        if m: v[m.group(1)]=[struct.unpack('<f',struct.pack('<I',int(m.group(2),16)))[0]]
        m=re.match(r'fmov (s\d+), (s\d+)',c)
        if m and m.group(2) in v: v[m.group(1)]=[v[m.group(2)][0]]
        m=re.match(r'(?:stur|str) ([dqs]\d+|wzr|w\d+), \[x19, #-0x([0-9a-f]+)\]',c)
        if m:
            slot=int(m.group(2),16)
            if m.group(1)=='wzr': v['@%x'%slot]=[0.0]
            elif m.group(1) in v: v['@%x'%slot]=v[m.group(1)][:4]
            else: v['@%x'%slot]=[m.group(1)]
    return v
for nm in sorted(miss):
    v=decode(miss[nm])
    print('%-14s'%nm, {k:[round(x,5) if isinstance(x,float) else x for x in val] for k,val in sorted(v.items()) if k.startswith('@') or k.startswith('d') or k.startswith('w')})
