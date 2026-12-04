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
nm_re=re.compile(r'add x8, x\d+, #0x[0-9a-f]+\s*;\s*"([a-z0-9_]+)"\s*$')
starts=[(i,a,nm_re.search(t.strip()).group(1)) for i,(a,t) in enumerate(ins) if nm_re.search(t.strip())]
rows=[]
for k,(i0,a0,nm) in enumerate(starts):
    i1=starts[k+1][0] if k+1<len(starts) else len(ins)
    ADR={};W={};V={};res={}; done=False
    for a,t in ins[i0:i1]:
        c=t.split(';')[0].strip()
        def g(p):
            m=re.match(p,c); return m
        x=g(r'adrp x(\d+), (0x[0-9a-f]+)')
        if x: ADR[int(x.group(1))]=int(x.group(2),16); continue
        x=g(r'add x(\d+), x(\d+), #(0x[0-9a-f]+)')
        if x: ADR[int(x.group(1))]=ADR.get(int(x.group(2)),0)+int(x.group(3),16); continue
        x=g(r'mov w(\d+), #0x([0-9a-f]+)$')
        if x: W[int(x.group(1))]=int(x.group(2),16); continue
        x=g(r'mov w(\d+), #0x([0-9a-f]+), lsl #(\d+)')
        if x: W[int(x.group(1))]=(int(x.group(2),16)<<int(x.group(3)))&0xffffffff; continue
        x=g(r'movk w(\d+), #0x([0-9a-f]+), lsl #(\d+)')
        if x: W[int(x.group(1))]=(W.get(int(x.group(1)),0)|(int(x.group(2),16)<<int(x.group(3))))&0xffffffff; continue
        x=g(r'dup v(\d+)\.2s, w(\d+)')
        if x: V[int(x.group(1))]=[f32(W.get(int(x.group(2)),0))]*2; continue
        x=g(r'movi v(\d+)\.2s, #0x([0-9a-f]+), lsl #24')
        if x: V[int(x.group(1))]=[f32(int(x.group(2),16)<<24)]*2; continue
        x=g(r'fmov v(\d+)\.2s, #([-\d.]+)')
        if x: V[int(x.group(1))]=[float(x.group(2))]*2; continue
        x=g(r'ldr d(\d+), \[x(\d+), #(0x[0-9a-f]+)\]')
        if x:
            ad=ADR.get(int(x.group(2)),0)+int(x.group(3),16); V[int(x.group(1))]=[pf(ad),pf(ad+4)]; continue
        x=g(r'orr v(\d+)\.16b, v(\d+)\.16b, v(\d+)\.16b')
        if x:
            p=V.get(int(x.group(2)),[None,None]); q=V.get(int(x.group(3)),[None,None])
            V[int(x.group(1))]=[q[0] if p[0] is None else p[0], p[1] if p[1] is not None else q[1]]; continue
        x=g(r'fmov w(\d+), s(\d+)')
        if x:
            v=V.get(int(x.group(2)),[None,None])
            W[int(x.group(1))]=0 if v[0] is None else struct.unpack('<I',struct.pack('<f',v[0]))[0]; continue
        x=g(r'f?mov s(\d+), s(\d+)')
        if x:
            v=V.get(int(x.group(2)))
            if v: V[int(x.group(1))]=list(v)
            continue
        # stores into the colour record
        for m in re.finditer(r'stur (xzr|wzr|w\d+|d\d+|q\d+), \[x19, #(-0x[0-9a-f]+)\]',c):
            src,off=m.group(1),int(m.group(2),16)
            if off==-0x20:
                if res: continue
                if src in ('xzr','wzr'): res[0]=res[1]=res[2]=0.0; done=True
                elif src[0]=='d': res[0],res[1]=V.get(int(src[1:]),[None,None]); done=True
                elif src[0]=='w': res[0]=f32(W.get(int(src[1:]),0))
            elif off==-0x1c:
                if src[0]=='d':
                    v=V.get(int(src[1:]),[None,None]); res[1]=v[0]
                    if v[1] is not None: res[2]=v[1]
            elif off==-0x18:
                if src in ('xzr','wzr'): res[2]=0.0
                elif src[0]=='w': res[2]=f32(W.get(int(src[1:]),0))
        m=re.match(r'sttr w(\d+), \[x19, #(-0x[0-9a-f]+)\]',c)
        if m and int(m.group(2),16)==-0x18: res[2]=f32(W.get(int(m.group(1)),0))
    rows.append((nm,a0,res.get(0),res.get(1),res.get(2)))
def fmt(x): return '%.5f'%x if isinstance(x,(int,float)) else ''
with open('named_colors.tsv','w') as fh:
    fh.write('name\tname_site\tred\tgreen\tblue\thex\n')
    for nm,a0,r,g2,bl in rows:
        ok=all(isinstance(x,(int,float)) for x in (r,g2,bl))
        hx='%02X%02X%02X'%tuple(max(0,min(255,round(x*255))) for x in (r,g2,bl)) if ok else ''
        fh.write('%s\t0x%x\t%s\t%s\t%s\t%s\n'%(nm,a0,fmt(r),fmt(g2),fmt(bl),hx))
full=[r for r in rows if all(isinstance(x,(int,float)) for x in r[2:])]
print('names %d, full RGB %d'%(len(rows),len(full)))
for chk in ('white','black','red','green','blue','yellow','cyan','magenta','orange','pink','purple','grey','gray','carbon','nitrogen','oxygen','hydrogen','sulfur','phosphorus','iron','zinc','sodium','magnesium','calcium','potassium','chlorine','helium','boron','fluorine','bromine','iodine','selenium'):
    m=[r for r in rows if r[0]==chk]
    print('%-12s %s'%(chk,'(%s, %s, %s)'%tuple(fmt(x) for x in m[0][2:]) if m else 'MISSING'))
