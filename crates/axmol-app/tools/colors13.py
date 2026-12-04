import json,re,struct
SO='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
data=open(SO,'rb').read()
def fb(u): return struct.unpack('<f',struct.pack('<I',u&0xffffffff))[0]
def at(a): return fb(struct.unpack_from('<I',data,a)[0])
b=json.load(open('evidence-bundle4.json'))
for r in b['records']:
    res=r.get('result')
    if r['operation']=='native_function_disassemble' and isinstance(res,dict) and str(res.get('entry'))=='0x11be04':
        A=res['assembly']; break
ins=[]
for x in A.splitlines():
    m=re.match(r'\s*(0x[0-9a-f]+)\s+[0-9a-f]{8}\s+(.*)',x)
    if m: ins.append((int(m.group(1),16),m.group(2).split(';')[0].strip(),m.group(2)))
sites=[(a,re.search(r'; "(.+)"',f).group(1)) for a,c,f in ins
       if c.startswith('add x8, x8, #') and re.search(r'; "(.+)"',f)]
order=[a for a,_ in sites]; names=dict(sites)
def fill(seg):
    """Track x-reg bases, v-reg float pairs, and colour slots -0x20/-0x1c/-0x18."""
    x={}; v={}; slot={}
    for a,c,f in seg:
        m=re.match(r'adrp (x\d+), (0x[0-9a-f]+)',c)
        if m: x[m.group(1)]=int(m.group(2),16); continue
        m=re.match(r'add (x\d+), (x\d+), #0x([0-9a-f]+)',c)
        if m and m.group(2) in x: x[m.group(1)]=x[m.group(2)]+int(m.group(3),16); continue
        m=re.match(r'(?:ldr|ldur) ([dq])(\d+), \[(x\d+), #0x([0-9a-f]+)\]',c)
        if m and m.group(3) in x:
            off=x[m.group(3)]+int(m.group(4),16)
            n=4 if m.group(1)=='q' else 2
            v['d'+m.group(2)]=[at(off+4*k) for k in range(n)]; continue
        m=re.match(r'mov(?:i|e)? v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',c)
        if m: v['d'+m.group(1)]=[fb(int(m.group(2),16)<<24)]*2; continue
        m=re.match(r'fmov v(\d+)\.2s, #([0-9.]+)',c)
        if m: v['d'+m.group(1)]=[float(m.group(2))]*2; continue
        m=re.match(r'mov (w\d+), #(0x[0-9a-f]+)',c)
        if m: v[m.group(1)]=[fb(int(m.group(2),16))]; continue
        m=re.match(r'(?:stur|str) ([dqs]\d+|wzr|xzr|w\d+), \[x19, #-0x(18|1c|20|24|28)\]',c)
        if not m: continue
        src=m.group(1); s=int(m.group(2),16)
        if src in ('wzr','xzr'): val=[0.0,0.0]
        elif src in v: val=v[src]
        else: continue
        if s==0x20:
            slot[0x20]=val[0]
            if len(val)>1: slot[0x1c]=val[1]
        elif s==0x1c: slot[0x1c]=val[0]
        elif s==0x18: slot[0x18]=val[0]
    return slot
out={}
for i in range(len(order)-1):
    s=fill(ins[order.index(order[i]):order.index(order[i+1])])
    if 0x20 in s and 0x18 in s:
        out[names[order[i]]]=(s[0x20],s.get(0x1c,0.0),s[0x18])
for n in ['white','black','red','green','blue','yellow','cyan','magenta','orange','pink','grey','gray','carbon','nitrogen','oxygen','hydrogen','sulfur','phosphorus','iron','zinc','gold','purple','teal','violet','forest','sea','lightpink','tv_green']:
    t=out.get(n)
    print('%-12s'%n, ('%.3f %.3f %.3f  #%02X%02X%02X'%(*t,*[round(max(0,min(1,c))*255) for c in t])) if t else 'MISSING')
print('decoded',len(out),'of',len(order))
json.dump(out,open('color_triples.json','w'),indent=0)
