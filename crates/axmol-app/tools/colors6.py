import json,re,struct
SO='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
D=open(SO,'rb').read()
b=json.load(open('evidence-bundle4.json'))
raw=None
for r in b['records']:
    res=r.get('result')
    if r['operation']=='native_function_disassemble' and isinstance(res,dict) and res.get('entry')=='0x11be04':
        raw=[x.strip() for x in res['assembly'].splitlines()]; break
f32=lambda u: struct.unpack('<f',struct.pack('<I',u&0xffffffff))[0]
def pf(a): return struct.unpack_from('<f',D,a)[0]
ins=[]
for l in raw:
    m=re.match(r'(0x[0-9a-f]+)\s+([0-9a-f]{8})\s+(.*)',l)
    if m: ins.append((int(m.group(1),16), m.group(3)))
# split into regions by name loads
names=[]
for i,(a,t) in enumerate(ins):
    g=re.search(r'add x8, x\d+, #0x[0-9a-f]+\s*;\s*"([a-z0-9_]+)"$',t.strip())
    if g: names.append((i,a,g.group(1)))
print('name sites',len(names))
rows=[]
for k,(i0,a0,nm) in enumerate(names):
    i1=names[k+1][0] if k+1<len(names) else len(ins)
    ADR={};W={};V={};rg=None;bl=None;site=None
    for a,t in ins[i0:i1]:
        c=t.split(';')[0].strip()
        g=re.match(r'adrp x(\d+), (0x[0-9a-f]+)',c)
        if g: ADR[int(g.group(1))]=int(g.group(2),16); continue
        g=re.match(r'add x(\d+), x(\d+), #(0x[0-9a-f]+)',c)
        if g: ADR[int(g.group(1))]=ADR.get(int(g.group(2)),0)+int(g.group(3),16); continue
        g=re.match(r'mov w(\d+), #0x([0-9a-f]+)$',c)
        if g: W[int(g.group(1))]=int(g.group(2),16); continue
        g=re.match(r'mov w(\d+), #0x([0-9a-f]+), lsl #(\d+)',c)
        if g: W[int(g.group(1))]=(int(g.group(2),16)<<int(g.group(3)))&0xffffffff; continue
        g=re.match(r'movk w(\d+), #0x([0-9a-f]+), lsl #(\d+)',c)
        if g: W[int(g.group(1))]=(W.get(int(g.group(1)),0)|(int(g.group(2),16)<<int(g.group(3))))&0xffffffff; continue
        g=re.match(r'dup v(\d+)\.2s, w(\d+)',c)
        if g: V[int(g.group(1))]=[f32(W.get(int(g.group(2)),0))]*2; continue
        g=re.match(r'movi v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',c)
        if g: V[int(g.group(1))]=[f32(int(g.group(2),16)<<24)]*2; continue
        g=re.match(r'fmov v(\d+)\.2s, #([-\d.]+)',c)
        if g: V[int(g.group(1))]=[float(g.group(2))]*2; continue
        g=re.match(r'ldr d(\d+), \[x(\d+), #(0x[0-9a-f]+)\]',c)
        if g:
            ad=ADR.get(int(g.group(2)),0)+int(g.group(3),16); V[int(g.group(1))]=[pf(ad),pf(ad+4)]; continue
        g=re.match(r'orr v(\d+)\.16b, v(\d+)\.16b, v(\d+)\.16b',c)
        if g:
            x=V.get(int(g.group(2)),[None,None]); y=V.get(int(g.group(3)),[None,None])
            V[int(g.group(1))]=[y[0] if x[0] is None else x[0], x[1] if x[1] is not None else y[1]]; continue
        g=re.match(r'fmov w(\d+), s(\d+)',c)
        if g:
            v=V.get(int(g.group(2))); W[int(g.group(1))]= 0 if not v or v[0] is None else struct.unpack('<I',struct.pack('<f',v[0]))[0]; continue
        g=re.match(r'stur d(\d+), \[x\d+, #-0x20\]',c)
        if g: rg=V.get(int(g.group(1))); site=a; continue
        g=re.match(r'stur w(\d+), \[x\d+, #-0x18\]',c)
        if g: bl=f32(W.get(int(g.group(1)),0)); continue
    rows.append((nm,a0,site,rg,bl))
with open('named_colors.tsv','w') as fh:
    fh.write('name\tname_site\trgb_site\tred\tgreen\tblue\thex\n')
    for nm,a0,site,rg,bl in rows:
        r,g2,b2=(rg or [None,None])+[bl]
        ok=all(isinstance(x,(int,float)) for x in (r,g2,b2))
        hx='%02X%02X%02X'%tuple(max(0,min(255,round(x*255))) for x in (r,g2,b2)) if ok else ''
        fmt=lambda x: ('%.5f'%x) if isinstance(x,(int,float)) else ''
        fh.write('%s\t0x%x\t%s\t%s\t%s\t%s\t%s\n'%(nm,a0,hex(site) if site else '',fmt(r),fmt(g2),fmt(b2),hx))
good=[r for r in rows if r[3] and r[4] is not None and all(isinstance(x,(int,float)) for x in r[3]) and isinstance(r[4],float)]
print('decoded with full RGB: %d / %d'%(len(good),len(rows)))
for chk in ('white','black','red','green','blue','yellow','cyan','magenta','orange','pink','purple','gray','grey','brown','carbon','nitrogen','oxygen','hydrogen','sulfur','phosphorus','iron','zinc','sodium','chlorine','helium','hotpink','lightorange','tv_blue'):
    m=[r for r in rows if r[0]==chk]
    print('%-13s %s'%(chk, ('(%.2f, %.2f, %.2f) @%s'%(m[0][3][0],m[0][3][1],m[0][4],hex(m[0][2]))) if m and m[0][3] and m[0][4] is not None else (m[0][0]+' no-rgb' if m else 'MISSING')))
