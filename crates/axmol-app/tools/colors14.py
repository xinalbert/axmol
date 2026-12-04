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
    if m: ins.append((int(m.group(1),16),m.group(2).split(';')[0].strip(),m.group(2)))
pos={a:i for i,(a,c,f) in enumerate(ins)}
sites=[(a,re.search(r'; "(.+?)"',f).group(1)) for a,c,f in ins
       if c.startswith('add x8, x8, #') and re.search(r'; "(.+?)"',f)]
order=[a for a,_ in sites]
def fvals(a,c,x):
    m=re.match(r'(?:ldr|ldur) ([dq])(\d+), \[(x\d+), #0x([0-9a-f]+)\]',c)
    if m and m.group(4) in x:
        off=x[m.group(4)]+int(m.group(5),16); n=4 if m.group(1)=='q' else 2
        return ['d'+m.group(2) if m.group(1)=='d' else 'q'+m.group(2), [at(off+4*k) for k in range(n)]]
    m=re.match(r'ldp q(\d+),q(\d+), \[(x\d+), #0x([0-9a-f]+)\]',c)
    if m and m.group(3) in x:
        off=x[m.group(3)]+int(m.group(4),16)
        v=[at(off+4*k) for k in range(8)]
        return [('pair',[('q'+m.group(1),v[:4]),('q'+m.group(2),v[4:])])]
    return None
def decode(pre,nxt):
    x={}; s={}; d={}; rgb={}
    for a,c,f in ins[pos[pre]:pos[nxt]]:
        m=re.match(r'adrp (x\d+), (0x[0-9a-f]+)',c)
        if m: x[m.group(1)]=int(m.group(2),16); continue
        m=re.match(r'add (x\d+), (x\d+), #0x([0-9a-f]+)',c)
        if m and m.group(2) in x: x[m.group(1)]=x[m.group(2)]+int(m.group(3),16); continue
        if c.startswith('ldp q'):
            r=fvals(a,c,x)
            if r:
                for nm,val in r[1]:
                    for k,v in enumerate(val): s[str(k)]=v  # unused; keep q regs below
                    for k,v in enumerate(val): s['%s.%d'%(nm,k)]=v
            continue
        if re.match(r'(?:ldr|ldur) [dq]',c):
            r=fvals(a,c,x)
            if r and r[0].startswith('d'):
                for k,v in enumerate(r[1]): s['d%s.'%r[0][1:]+str(k)]=v; 
                s[r[0]]=r[1]
            elif r and r[0].startswith('q'):
                for k,v in enumerate(r[1]): s['q%s.%d'%(r[0][1:],k)]=v
            continue
        m=re.match(r'(?:mov|movk)\s+w(\d+), #0x([0-9a-f]+)(?:, lsl #(\d+))?',c)
        if m:
            i=int(m.group(1)); cur=w.get(i,0) if (w:=globals().setdefault('W',{})) else 0
            W[i]=(W.get(i,0)&~((0xffff)<<int(m.group(3) or 0)))|(int(m.group(2),16)<<int(m.group(3) or 0)) if m.group(3) else int(m.group(2),16)
            s['w%d'%i]=[fb(W[i])]; continue
        m=re.match(r'mov(?:i|e)? v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',c)
        if m: v0=fb(int(m.group(2),16)<<24); s['d'+m.group(1)]=[v0,v0]; continue
        m=re.match(r'fmov v(\d+)\.2s, #([0-9.]+)',c)
        if m: s['d'+m.group(1)]=[float(m.group(2))]*2; continue
        m=re.match(r'(?:stur|str) (wzr|xzr|w\d+|[ds]\d+), \[x19, #-0x(20|1c|18)\]',c)
        if not m: continue
        src=m.group(1); slot=int(m.group(2),16)
        if src=='wzr': rgb[slot]=0.0; continue
        if src in W: rgb[slot]=fb(W[src]); continue
        key=None
        if src.startswith('s'):
            dnum=int(re.match(r's(\d+)',src).group(1))
            if src in s: rgb[slot]=s[src][0]
            elif 'd%d.0'%dnum in s: rgb[slot]=s['d%d.0'%dnum]
        elif src.startswith('d'):
            n=src[1:]
            if 'd%s.0'%n in s: rgb[slot]=s['d%s.0'%n]
            if 'd%s.1'%n in s: rgb[slot-4]=s['d%s.1'%n]
        if slot in rgb: pass
    return rgb
W={}
res={}
for i in range(len(order)-1):
    r=decode(order[i],order[i+1])
    if 0x20 in r and 0x18 in r: res[sites[i][1]]=(r[0x20],r.get(0x1c,(r[0x20]+r[0x18])/2),r[0x18])
    else: res.setdefault(sites[i][1],None)
for n in ['white','black','red','green','blue','yellow','cyan','magenta','orange','pink','grey','gray','carbon','nitrogen','oxygen','hydrogen','sulfur','phosphorus','iron','zinc','gold']:
    t=res.get(n)
    print('%-12s'%n, ('%.3f %.3f %.3f #%02X%02X%02X'%(*t,*[round(max(0,min(1,c))*255) for c in t])) if t else 'UNRESOLVED')
ok=[k for k,v in res.items() if v]
inr=[k for k,v in res.items() if v and all(0<=c<=1 for c in v)]
print('decoded',len(ok),'in-range',len(inr),'of',len(res))
json.dump({k:v for k,v in res.items() if v},open('color_triples.json','w'),indent=0)
