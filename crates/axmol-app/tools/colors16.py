import json,re,struct
SO='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
data=open(SO,'rb').read()
def fb(u): return struct.unpack('<f',struct.pack('<I',u&0xffffffff))[0]
def at(a): return fb(struct.unpack_from('<I',data,a)[0])
b=json.load(open('evidence-bundle4.json'))
A=[r for r in b['records'] if r['operation']=='native_function_disassemble' and isinstance(r.get('result'),dict) and str(r['result'].get('entry'))=='0x11be04'][0]['result']['assembly']
ins=[]
for x in A.splitlines():
    m=re.match(r'\s*(0x[0-9a-f]+)\s+([0-9a-f]{8})\s+(.*)',x)
    if m: ins.append((int(m.group(1),16),m.group(3)))
pos={a:i for i,(a,c) in enumerate(ins)}
sites=[(a,re.search(r'; "(.+?)"',c).group(1)) for a,c in ins
       if c.strip().startswith('add x8, x8, #') and re.search(r'; "(.+?)"',c)]
def W_track(seg):
    """returns dict name->(r,g,b) using last-wins on [-0x20,-0x1c,-0x18]"""
    pages={}; w={}; d={}
    for a,c in seg:
        t=c.strip()
        m=re.match(r'adrp (x\d+), (0x[0-9a-f]+)',t)
        if m: pages[m.group(1)]=int(m.group(2),16); continue
        m=re.match(r'mov (w\d+), #(0x[0-9a-f]+)',t)
        if m: w[m.group(1)]=int(m.group(2),16); continue
        m=re.match(r'movk (w\d+), #(0x[0-9a-f]+), lsl #16',t)
        if m: w[m.group(1)]=(w.get(m.group(1),0)&0xffff)|(int(m.group(2),16)<<16); continue
        m=re.match(r'(?:ldr|ldur) d(\d+), \[(x\d+), #0x([0-9a-f]+)\]',t)
        if m and m.group(2) in pages:
            off=pages[m.group(2)]+int(m.group(3),16)
            d['d'+m.group(1)]=(at(off),at(off+4)); continue
        m=re.match(r'(?:ldr|ldur) q(\d+), \[(x\d+), #0x([0-9a-f]+)\]',t)
        if m and m.group(2) in pages:
            off=pages[m.group(2)]+int(m.group(3),16)
            d['d'+m.group(1)]=[at(off+4*k) for k in range(4)][0:2]; continue
        m=re.match(r'mov(?:i|e)? v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',t)
        if m:
            v=fb(int(m.group(2),16)<<24); d['d'+m.group(1)]=(v,v); continue
        m=re.match(r'fmov v(\d+)\.2s, #([0-9.]+)',t)
        if m: d['d'+m.group(1)]=(float(m.group(2)),)*2; continue
        m=re.match(r'(?:stur|str) (wzr|w\d+|s\d+|d\d+), \[x19, #-0x(20|1c|18)\]',t)
        if not m: continue
        src,slot=m.group(1),int(m.group(2),16)
        if src=='wzr': rgb[slot]=0.0
        elif src in w: rgb[slot]=fb(w[src])
        elif src.startswith('d'):
            v=d.get(src)
            if v: rgb[slot]=v[0]; rgb[slot-4]=v[1]
        elif src.startswith('s'):
            v=d.get('d'+src[1:])
            if v: rgb[slot]=v[0]
    return rgb
res={}
for i,(a,nm) in enumerate(sites):
    nxt=sites[i+1][0] if i+1<len(sites) else None
    seg=ins[pos[a]:(pos[nxt] if nxt else pos[a]+90)]
    r=fill(seg) if False else None
    # inline fill
    pages={}; w={}; d={}; rgb={}
    for a2,c2 in seg:
        t=c2.strip()
        m=re.match(r'adrp (x\d+), (0x[0-9a-f]+)',t)
        if m: pages[m.group(1)]=int(m.group(2),16); continue
        m=re.match(r'mov (w\d+), #(0x[0-9a-f]+)',t)
        if m: w[m.group(1)]=int(m.group(2),16); continue
        m=re.match(r'movk (w\d+), #(0x[0-9a-f]+), lsl #16',t)
        if m: w[m.group(1)]=(w.get(m.group(1),0)&0xffff)|(int(m.group(2),16)<<16); continue
        m=re.match(r'(?:ldr|ldur) ([dq])(\d+), \[(x\d+), #0x([0-9a-f]+)\]',t)
        if m and m.group(3) in pages:
            off=pages[m.group(3)]+int(m.group(4),16)
            n=4 if m.group(1)=='q' else 2
            d['d'+m.group(2)]=tuple(at(off+4*k) for k in range(n)); continue
        m=re.match(r'mov(?:i|e)? v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',t)
        if m: v=fb(int(m.group(2),16)<<24); d['d'+m.group(1)]=(v,v); continue
        m=re.match(r'fmov v(\d+)\.2s, #([0-9.]+)',t)
        if m: d['d'+m.group(1)]=(float(m.group(2)),)*2; continue
        m=re.match(r'(?:stur|str) (wzr|w\d+|s\d+|d\d+), \[x19, #-0x(20|1c|18)\]',t)
        if not m: continue
        src,slot=m.group(1),int(m.group(2),16)
        if src=='wzr': rgb[slot]=0.0
        elif src in w: rgb[slot]=fb(w[src])
        elif src[0]=='d' and src in d:
            v=d[src]; rgb[slot]=v[0]
            if len(v)>1: rgb[slot-4]=v[1]
        elif src[0]=='s' and 'd'+src[1:] in d: rgb[slot]=d['d'+src[1:]][0]
    if 0x20 in rgb and 0x18 in rgb:
        g=rgb.get(0x1c,(rgb[0x20]+rgb[0x18])/2.0)
        res[nm]=(rgb[0x20],g,rgb[0x18])
for n in ['white','black','red','green','blue','yellow','cyan','magenta','orange','pink','grey','gray','carbon','nitrogen','oxygen','hydrogen','sulfur','phosphorus','iron','zinc','gold','purple','teal','violet','limegreen','forest','sea','lightpink','tv_green','darkgreen','radiohotpink']:
    t=res.get(n)
    print('%-13s'%n, ('%.3f %.3f %.3f  #%02X%02X%02X'%(*t,*[round(max(0,min(1,c))*255) for c in t])) if t else 'UNRESOLVED')
ok=[k for k,v in res.items() if all(0<=c<=1 for c in v)]
print('resolved',len(res),'in-range',len(ok),'of',len(sites))
json.dump(res,open('color_triples.json','w'),indent=0)
