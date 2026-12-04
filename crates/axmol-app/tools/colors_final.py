import json,re,struct
SO='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
D=open(SO,'rb').read()
b=json.load(open('evidence-bundle4.json'))
raw=None
for r in b['records']:
    res=r.get('result')
    if r.get('operation')=='native_function_disassemble' and isinstance(res,dict) and res.get('entry')=='0x11be04':
        raw=[x.strip() for x in res['assembly'].splitlines()]; break
f32=lambda u: struct.unpack('<f',struct.pack('<I',u&0xffffffff))[0]
def pf(a): return struct.unpack_from('<f',D,a)[0]
ins=[]
for l in raw:
    m=re.match(r'(0x[0-9a-f]+)\s+([0-9a-f]{8})\s+(.*)',l)
    if m: ins.append((int(m.group(1),16), m.group(3)))
ADR={};W={};V={}
cur={'rgbsrc':None,'rgbd':None,'blue':None,'bluew':None}
rows=[]; pending=None; name=None
for a,t in ins:
    c=t.split(';')[0].strip()
    g=re.match(r'adrp x(\d+), (0x[0-9a-f]+)',c)
    if g: ADR[int(g.group(1))]=int(g.group(2),16); continue
    g=re.match(r'add x(\d+), x(\d+), #(0x[0-9a-f]+)',c)
    if g: ADR[int(g.group(1))]=ADR.get(int(g.group(2)),0)+int(g.group(3),16)
    gn=re.search(r';\s*"([a-z0-9_\-]+)"',t)
    if gn:   # name loaded: register pending tuple with THIS name
        if pending: rows.append((gn.group(1),a,pending)); pending=None
        continue
    g=re.match(r'mov w(\d+), #0x([0-9a-f]+)$',c)
    if g: W[int(g.group(1))]=int(g.group(2),16); continue
    g=re.match(r'mov w(\d+), #0x([0-9a-f]+), lsl #(\d+)',c)
    if g: W[int(g.group(1))]=(int(g.group(2),16)<<int(g.group(3)))&0xffffffff; continue
    g=re.match(r'movk w(\d+), #0x([0-9a-f]+), lsl #(\d+)',c)
    if g: W[int(g.group(1))]=(W.get(int(g.group(1)),0)|(int(g.group(2),16)<<int(g.group(3))))&0xffffffff; continue
    g=re.match(r'ldr d(\d+), \[x(\d+), #(0x[0-9a-f]+)\]',c)
    if g: V[int(g.group(1))]=('pool',ADR.get(int(g.group(2)),0)+int(g.group(3),16)); continue
    g=re.match(r'movi v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',c)
    if g: V[int(g.group(1))]=('imm',f32(int(g.group(2),16)<<24),f32(int(g.group(2),16)<<24)); continue
    g=re.match(r'fmov v(\d+)\.2s, #([-\d.]+)',c)
    if g: V[int(g.group(1))]=('imm',float(g.group(2)),float(g.group(2))); continue
    g=re.match(r'orr v(\d+)\.16b, v(\d+)\.16b, v(\d+)\.16b',c)
    if g:
        x=V.get(int(g.group(2))); y=V.get(int(g.group(3)))
        def lo(v): return pf(v[1]) if v and v[0]=='pool' else (v[1] if v else None)
        def hi(v): return pf(v[1]+4) if v and v[0]=='pool' else (v[2] if v else None)
        a1,b1,a2,b2=lo(x),hi(x),lo(y),hi(y)
        V[int(g.group(1))]=('calc', a2 if a1 is None else a1, b1 if b2 is None else b2); continue
    g=re.match(r'ins v(\d+)\.s\[#(\d+)\], w(\d+)',c) or re.match(r'ins v(\d+)\.s\[\#(\d+)\], w(\d+)',c)
    if g:
        d=V.get(int(g.group(1))); base=[None,None]
        if d: base=[d[1],d[2]] if d[0]!='pool' else [pf(d[1]),pf(d[1]+4)]
        base[int(g.group(2))]=f32(W.get(int(g.group(3)),0))
        V[int(g.group(1))]=('calc',base[0],base[1]); continue
    g=re.match(r'stur d(\d+), \[x\d+, #-0x20\]',c)
    if g:
        d=V.get(int(g.group(1))); vals=None
        if d: vals=[d[1],d[2]] if d[0]!='pool' else [pf(d[1]),pf(d[1]+4)]
        pending={'rg':vals,'src':d[1] if (d and d[0]=='pool') else None}; continue
    g=re.match(r'stur w(\d+), \[x\d+, #-0x18\]',c)
    if g and pending is not None:
        pending['blue']=f32(W.get(int(g.group(1)),0)); pending['site']=a
        rows.append(None); rows.pop()  # store on next name instead
        continue
print('pending rows',len(rows))
out=[]
for nm,addr,p in rows:
    rg=p['rg']; bl=p.get('blue')
    vals=[round(x,5) if isinstance(x,(int,float)) else '?' for x in (rg or [None,None])]+[round(bl,5) if bl is not None else '?']
    out.append((nm,hex(addr),vals))
with open('named_colors.tsv','w') as fh:
    fh.write('name\tsite\tred\tgreen\tblue\n')
    for nm,ad,v in out: fh.write('%s\t%s\t%s\t%s\t%s\n'%(nm,ad,v[0],v[1],v[2]))
print('named colors decoded',len(out))
for chk in ('white','black','red','green','blue','grey','carbon','nitrogen','oxygen','hydrogen','sulfur'):
    m=[o for o in out if o[0]==chk]
    print('%-10s %s'%(chk, m[0][2] if m else 'MISSING'))
