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
    if m: ins.append((int(m.group(1),16),m.group(2).strip()))
N=len(ins)
# every name-materialisation site, any destination register
sites=[]
for i,(a,c) in enumerate(ins):
    m=re.match(r'add (x\d+), x\d+, #0x([0-9a-f]+)\s*; "(.+?)"$',c)
    if m: sites.append((i,a,m.group(3)))
print('name sites:',len(sites))
SLOTS=(-0x20,-0x1c,-0x18)
def decode(i0,i1):
    pages={}; w={}; q={}; rgb={}
    for i in range(i0,i1):
        a,c=ins[i]
        m=re.match(r'adrp (x\d+), (0x[0-9a-f]+)',c)
        if m: pages[m.group(1)]=int(m.group(2),16); continue
        m=re.match(r'(?:mov|orr) (w\d+), (?:wzr, )?#(0x[0-9a-f]+)(?:, lsl #(\d+))?',c)
        if m:
            sh=int(m.group(3) or 0)
            if sh==0: w[m.group(1)]=int(m.group(2),16)
            else: w[m.group(1)]=(w.get(m.group(1),0)&~(0xffff<<sh))|(int(m.group(2),16)<<sh)
            continue
        m=re.match(r'(?:ldr|ldur) ([dq])(\d+), \[(x\d+), #(0x[0-9a-f]+)\]',c)
        if m and m.group(3) in pages:
            off=pages[m.group(3)]+int(m.group(4),16)
            n=4 if m.group(1)=='q' else 2
            q['d'+m.group(2)]=[at(off+4*k) for k in range(n)]
            continue
        m=re.match(r'ldp ([dq])(\d+),([dq])(\d+), \[(x\d+), #(0x[0-9a-f]+)\]',c)
        if m and m.group(5) in pages:
            off=pages[m.group(5)]+int(m.group(6),16)
            q['d'+m.group(2)]=[at(off+4*k) for k in range(4)]
            q['d'+m.group(4)]=[at(off+16+4*k) for k in range(4)]
            continue
        m=re.match(r'mov(?:i|e)? v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',c)
        if m: q['d'+m.group(1)]=[fb(int(m.group(2),16)<<24)]*2; continue
        m=re.match(r'fmov v(\d+)\.2s, #([0-9.]+)',c)
        if m: q['d'+m.group(1)]=[float(m.group(2))]*2; continue
        m=re.match(r'fmov (s\d+), #([0-9.]+)',c)
        if m: q['s'+m.group(1)[1:]]=[float(m.group(2))]; continue
        m=re.match(r'(?:stur|str) (wzr|xzr|[wx]\d+|[sdq]\d+), \[x19, #-0x([0-9a-f]+)\]',c)
        if not m: continue
        src=m.group(1); slot=-int(m.group(2),16)
        if slot not in SLOTS: continue
        if src=='wzr': rgb[slot]=0.0; continue
        if src=='xzr': rgb[slot]=0.0; rgb[slot+4]=0.0; continue
        if src in w: rgb[slot]=fb(w[src]); continue
        if src[0] in 'dq':
            v=q.get(src if src[0]=='d' else src) or q.get('d'+src[1:])
            if v:
                rgb[slot]=v[0]
                if slot+4 in SLOTS and len(v)>1: rgb[slot+4]=v[1]
                continue
        if src[0]=='s':
            v=q.get('d'+src[1:])
            rgb[slot]= (v[0] if v else None); continue
    return rgb
out={}; unresolved=[]
for k,(i,a,nm) in enumerate(sites):
    nxt=sites[k+1][0] if k+1<len(sites) else N
    r=decode(i,min(nxt,i+140))
    if all(s in r and r[s] is not None for s in SLOTS):
        t=tuple(r[s] for s in SLOTS)
        if all(-0.001<=v<=1.001 for v in t): out[nm]=[round(v,5) for v in t]
        else: unresolved.append((nm,'range',[r.get(s) for s in SLOTS]))
    else: unresolved.append((nm,'missing',[r.get(s) for s in SLOTS]))
for n in ['red','green','blue','white','black','yellow','cyan','magenta','orange','pink','grey','carbon','nitrogen','oxygen','sulfur','iron','gold']:
    t=out.get(n); print('%-10s'%n, ('%.3f %.3f %.3f #%02X%02X%02X'%(*t,*[round(max(0,min(1,c))*255) for c in t])) if t else 'UNRESOLVED')
print('resolved',len(out),'unresolved',len(unresolved))
print('unresolved names:',[u[0] for u in unresolved][:40])
json.dump(out,open('color_triples.json','w'),indent=0)
