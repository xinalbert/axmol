import json,re,struct
SO='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
data=open(SO,'rb').read()
def fb(u): return struct.unpack('<f',struct.pack('<I',u&0xffffffff))[0]
def at(a): return fb(struct.unpack_from('<I',data,a)[0])
b=json.load(open('evidence-bundle4.json'))
A=[r for r in b['records'] if r['operation']=='native_function_disassemble' and isinstance(r.get('result'),dict) and str(r['result'].get('entry'))=='0x11be04'][0]['result']['assembly']
ins=[]
for x in A.splitlines():
    m=re.match(r'\s*(0x[0-9a-f]+)\s+[0-9a-f]{8}\s+(.*)',x)
    if m: ins.append((int(m.group(1),16),m.group(2)))
pos={a:i for i,(a,c) in enumerate(ins)}
sites=[(int(re.match(r'\s*(0x[0-9a-f]+)',x).group(1),16), re.search(r'; "(.+?)"',x).group(1))
       for x in A.splitlines()
       if re.match(r'\s*0x[0-9a-f]+\s+[0-9a-f]{8}\s+add x8, x8, #',x) and re.search(r'; "(.+?)"',x)]
res={}
for i,(a,nm) in enumerate(sites):
    nxt=sites[i+1][0] if i+1<len(sites) else None
    lo,hi=pos[a], (pos[nxt] if nxt else len(ins))
    seg=ins[lo:min(hi,lo+90)]
    red=grn=blu=None; pool=None
    for x,c in seg:
        m=re.match(r'(?:ldp|ldr) ([dq]\d+),(?:[dq]\d+,)? \[(x\d+), #0x([0-9a-f]+)\]',c)
        if m and 0x3d4000<=0x3d4000: pass
        m=re.match(r'(?:ldur|ldr) (d\d+|q\d+), \[(x\d+), #0x([0-9a-f]+)\]',c)
        if m:
            off=xbase(x,m.group(2)) if False else None
        m=re.match(r'ldp d(\d+),d(\d+), \[x\d+, #0x([0-9a-f]+)\]',c)
        if m: pool=int(m.group(3),16); pnum=(m.group(1),m.group(2))
    # resolve adrp page for the ldp site
    if pool is not None:
        page=None
        for x,c in ins[max(0,lo):pos[[a2 for a2,c2 in ins if a2>pool and 'adrp' in c2][-1]] if False else 0:0:
            pass
    res[nm]=(pool,)
print('sites',len(sites))
# simpler: collect adrp pages then for each ldp/ldr from x9/x8 compute const addr
pages={}
for x,c in ins:
    m=re.match(r'adrp (x\d+), (0x[0-9a-f]+)',c)
    if m: pages[x]=int(m.group(2),16)
out={}
for i,(a,nm) in enumerate(sites):
    nxt=sites[i+1][0] if i+1<len(sites) else a+0x400
    lo,hi=pos[a],pos[nxt]
    vals=[]; imms=[]
    for x,c in ins[lo:min(hi,lo+120)]:
        m=re.match(r'(?:ldp d\d+,d\d+|ldr d\d+), \[x(\d+), #0x([0-9a-f]+)\]',c)
        if m:
            pg=pages.get('x'+m.group(1))
            if pg is not None and 0x3d4000<=pg+int(m.group(2),16)<0x3f4000:
                off=pg+int(m.group(2),16)
                n=4 if c.startswith('ldp') else 2
                vals=[at(off+4*k) for k in range(n)]
        m=re.match(r'mov w\d+, #0x([0-9a-f]+)',c)
        if m: imms.append(int(m.group(1),16))
        m=re.match(r'movk w\d+, #0x([0-9a-f]+), lsl #16',c)
        if m and imms: imms[-1]|=int(m.group(1),16)<<16
    tri=None
    if len(vals)>=3: tri=(vals[0],vals[1],vals[2])
    elif len(vals)==2: tri=(vals[0],vals[1],fb(imms[0]) if imms else None)
    elif len(imms)>=3: tri=tuple(fb(v) for v in imms[:3])
    elif len(imms)==2: tri=(fb(imms[0]),fb(imms[0]),fb(imms[1]))
    if tri and all(v is not None for v in tri) and all(0<=v<=1 for v in tri): out[nm]=tri
for n in ['white','black','red','green','blue','yellow','cyan','magenta','orange','pink','grey','gray','carbon','nitrogen','oxygen','hydrogen','sulfur','phosphorus','iron','zinc','gold']:
    t=out.get(n); print('%-12s'%n, ('%.3f %.3f %.3f #%02X%02X%02X'%(*t,*[round(c*255) for c in t])) if t else 'UNRESOLVED')
print('resolved',len(out))
json.dump(out,open('color_triples.json','w'),indent=0)
