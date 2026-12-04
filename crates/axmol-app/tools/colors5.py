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
name=None; ADR={}; W={}; V={}; rows=[]; cur=None
for a,t in ins:
    c=t.split(';')[0].strip()
    g=re.match(r'adrp x(\d+), (0x[0-9a-f]+)',c)
    if g: ADR[int(g.group(1))]=int(g.group(2),16); continue
    g=re.match(r'add x(\d+), x(\d+), #(0x[0-9a-f]+)',c)
    if g: ADR[int(g.group(1))]=ADR.get(int(g.group(2)),0)+int(g.group(3),16)
    gn=re.search(r';\s*"([a-z0-9_]+)"$',t.strip())
    if gn and 'add x8' in c:
        name=gn.group(1); cur=None; continue
    if gn and name is None: name=gn.group(1); continue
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
    g=re.match(r'orr v(\d+)\.16b, v(\d+)\.16b, v(\d+)\.16b',c)
    if g:
        x=V.get(int(g.group(2)),[None,None]); y=V.get(int(g.group(3)),[None,None])
        V[int(g.group(1))]=[y[0] if x[0] is None else x[0], x[1] if x[1] is not None else y[1]]
    if not name: continue
    g=re.match(r'stur d(\d+), \[x\d+, #-0x20\]',c)
    if g: cur=list(V.get(int(g.group(1)),[None,None])); continue
    g=re.match(r'stur w(\d+), \[x\d+, #-0x18\]',c)
    if g:
        rg=cur or [None,None]
        rows.append((name,a,rg[0],rg[1],f32(W.get(int(g.group(1)),0))))
        name=None; cur=None
with open('named_colors.tsv','w') as fh:
    fh.write('name\tsite\tred\tgreen\tblue\thex\n')
    for n,a,r,g2,bl in rows:
        hx='' if None in (r,g2,bl) else '%02X%02X%02X'%tuple(max(0,min(255,round(x*255))) for x in (r,g2,bl))
        fh.write('%s\t0x%x\t%s\t%s\t%s\t%s\n'%(n,a,round(r,5),round(g2,5),round(bl,5),hx))
print('colours decoded:',len(rows))
for chk in ('white','black','red','green','blue','yellow','cyan','magenta','orange','purple','pink','gray','grey','carbon','nitrogen','oxygen','hydrogen','sulfur','phosphorus','iron','zinc','sodium','chlorine','helium'):
    m=[x for x in rows if x[0]==chk]
    if m: n,a,r,g2,bl=m[0]; print('%-11s 0x%06x  (%.3f, %.3f, %.3f)'%(n,a,r,g2,bl))
    else: print('%-11s MISSING'%chk)
