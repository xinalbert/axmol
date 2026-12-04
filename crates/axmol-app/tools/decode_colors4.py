import json,re,struct
SO='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
D=open(SO,'rb').read()
b=json.load(open('evidence-bundle4.json'))
for r in b['records']:
    res=r.get('result')
    if r['operation']=='native_function_disassemble' and isinstance(res,dict) and res.get('entry')=='0x11be04':
        L=[x.strip() for x in res['assembly'].splitlines()]; break
ins=[]
for l in L:
    m=re.match(r'(0x[0-9a-f]+)\s+([0-9a-f]{8})\s+(.*)',l)
    if m: ins.append([int(m.group(1),16), m.group(3)])
f32=lambda u: struct.unpack('<f',struct.pack('<I',u&0xffffffff))[0]
pool=lambda a: struct.unpack_from('<f',D,a)[0]
# ---- forward pass, tracking register values; RGB tuple written just before each name ----
W={};VV={};ADR={}
last_d=None; last_d_addr=None; hist=[]
for i,(a,t) in enumerate(ins):
    c=t.split(';')[0].strip()
    g=re.match(r'adrp x(\d+), (0x[0-9a-f]+)',c)
    if g: ADR[int(g.group(1))]=int(g.group(2),16); continue
    g=re.match(r'add x(\d+), x(\d+), #(0x[0-9a-f]+)',c)
    if g:
        ADR[int(g.group(1))]=ADR.get(int(g.group(2)),0)+int(g.group(3),16)
        gn=re.search(r';\s*"([a-z0-9_]+)"',t)
        if gn: hist.append(('name',a,gn.group(1)))
        continue
    g=re.match(r'mov w(\d+), #0x([0-9a-f]+)$',c)
    if g: W[int(g.group(1))]=int(g.group(2),16)&0xffffffff; continue
    g=re.match(r'mov w(\d+), #0x([0-9a-f]+), lsl #(\d+)',c)
    if g: W[int(g.group(1))]=(int(g.group(2),16)<<int(g.group(3)))&0xffffffff; continue
    g=re.match(r'movk w(\d+), #0x([0-9a-f]+), lsl #(\d+)',c)
    if g: W[int(g.group(1))]=(W.get(int(g.group(1)),0)|(int(g.group(2),16)<<int(g.group(3))))&0xffffffff; continue
    g=re.match(r'fmov v(\d+)\.2s, #([-\d.]+)',c)
    if g: VV[int(g.group(1))]=[float(g.group(2)),float(g.group(2))]
    # movi d/s + lsl #24 -> two equal floats
    g=re.match(r'movi v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',c)
    if g: VV[int(g.group(1))]=[f32(int(g.group(2),16)<<24)]*2
    g=re.match(r'orr v(\d+)\.16b, v(\d+)\.16b, v(\d+)\.16b',c)
    if g:
        x=VV.get(int(g.group(2)),[None,None]); y=VV.get(int(g.group(3)),[None,None])
        VV[int(g.group(1))]=[x[0] if x[0] is not None else y[0], x[1] if x[1] is not None else y[1]]
    g=re.match(r'ldr d(\d+), \[x(\d+), #(0x[0-9a-f]+)\]',c)
    if g:
        ad=ADR.get(int(g.group(2)),0)+int(g.group(3),16); VV[int(g.group(1))]=[pool(ad),pool(ad+4)]
    g=re.match(r'ins v(\d+)\.s\[\#(\d+)\], w(\d+)',c)
    if g:
        v=VV.setdefault(int(g.group(1)),[None,None]); v[int(g.group(2))]=f32(W.get(int(g.group(3)),0))
    g=re.match(r'stur d(\d+), \[x\d+, #-0x20\]',c)
    if g: last_d,list_d_addr=VV.get(int(g.group(1))),a
    g=re.match(r'stur w(\d+), \[x\d+, #-0x18\]',c)
    if g:
        if last_d: hist.append(('tuple',a,[round(last_d[0],5),round(last_d[1],5),round(f32(W.get(int(g.group(1)),0)),5)])); last_d=None
    g=re.search(r'add x\d+, x\d+, #0x[0-9a-f]+\s*;\s*"([a-z0-9_]+)"',t)
    if g: hist.append(('name',a,g.group(1)))
# pair: the tuple immediately BEFORE each name
rows=[];cur={}
tuples=[h for h in hist if h[0]=='tuple']
names=[h for h in hist if h[0]=='name']
ti=0
for na,naddr in [(h[2],h[1]) for h in names]:
    best=None
    for taddr,vals in [(h[1],h[2]) for h in tuples]:
        if taddr<naddr and (best is None or taddr>best[0]): best=(taddr,vals)
    rows.append((na,naddr,best[0] if best else None,best[1] if best else None))
with open('named_colors.tsv','w') as fh:
    fh.write('name\tname_site\trgb_site\tred\tgreen\tblue\n')
    for n,ns,ts,v in rows: fh.write('%s\t0x%x\t%s\t%s\t%s\t%s\n'%(n,ns,hex(ts) if ts else '',v[0] if v else '',v[1] if v else '',v[2] if v else ''))
print('names',len(rows),'tuples',len(tuples))
for chk in ('carbon','nitrogen','oxygen','hydrogen','sulfur','white','black','grey','blue','green','red','yellow','cyan','magenta','orange','purple','tv_red','tv_green','tv_blue','pink'):
    m=[r for r in rows if r[0]==chk]
    print('%-10s'%chk, m[0][3] if m else 'MISSING', 'site',hex(m[0][1]) if m else '')
