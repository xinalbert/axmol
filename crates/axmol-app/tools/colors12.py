import json,re,struct,csv
SO='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
data=open(SO,'rb').read()
def fb(u): return struct.unpack('<f',struct.pack('<I',u&0xffffffff))[0]
def at(a): return fb(struct.unpack_from('<I',data,a)[0])
b=json.load(open('evidence-bundle4.json'))
for r in b['records']:
    res=r.get('result')
    if r['operation']=='native_function_disassemble' and isinstance(res,dict) and res.get('entry')=='0x11be04':
        A=res['assembly']; break
ins=[]
for x in A.splitlines():
    m=re.match(r'\s*(0x[0-9a-f]+)\s+[0-9a-f]{8}\s+(.*)',x)
    if m: ins.append((int(m.group(1),16),m.group(2).split(';')[0].strip(),m.group(2)))
# ordered name sites
sites=[]
for i,(a,c,f) in enumerate(ins):
    m=re.search(r'; "(.+)"',f)
    if m and c.startswith('add x8, x8, #'): sites.append((a,m.group(1)))
print('name sites:',len(sites))
order=[a for a,_ in sites]; names={a:n for a,n in sites}
def window(pre,nxt):
    lo,hi=order.index(pre),order.index(nxt)
    return ins[lo:hi+1]          # from pre's `add` up to nxt's `add`
def triple(seg):
    x={}; v={}; out={}
    for a,c,f in seg:
        m=re.match(r'adrp (x\d+), (0x[0-9a-f]+)',c)
        if m: x[m.group(1)]=int(m.group(2),16)
        m=re.match(r'add (x\d+), (x\d+), #0x([0-9a-f]+)',c)
        if m and m.group(2) in x: x[m.group(1)]=x[m.group(2)]+int(m.group(3),16)
        m=re.match(r'(?:ldr|ldur) ([dqs]\d+), \[(x\d+), #0x([0-9a-f]+)\]',c)
        if m and m.group(2) in x:
            off=x[m.group(2)]+int(m.group(3),16)
            n=4 if m.group(1)[0]=='q' else (2 if m.group(1)[0]=='d' else 1)
            v[m.group(1)]=[at(off+4*k) for k in range(n)]
        m=re.match(r'movi v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',c)
        if m: v['d'+m.group(1)]=[0.0,fb(int(m.group(2),16)<<24)]
        m=re.match(r'fmov v(\d+)\.2s, #([0-9.]+)',c)
        if m: v['d'+m.group(1)]=[float(m.group(2))]*2
        m=re.match(r'mov (w\d+), #(0x[0-9a-f]+)',c)
        if m: v[m.group(1)]=[fb(int(m.group(2),16))]
        m=re.match(r'(?:stur|str) (x?zr|wzr|[dqs]\d+|w\d+|x\d+), \[x19, #-0x(20|1c|18)\]',c)
        if m:
            slot=int(m.group(2),16); src=m.group(1)
            if src in ('wzr','xzr'): out[slot]=0.0
            elif src=='x19': pass
            elif src in v: out[slot]=v[src][0]
            elif src.startswith('d') and src in v: out[slot]=v[src][0]
            elif re.match(r'[dq]\d+',src) and src in v: out[slot]=v[src][0 if slot!=0x1c else 1]
    return out
res={}
for i in range(len(order)-1):
    t=triple(window(order[i],order[i+1]))
    if len(t)>=3: res[names[order[i]]]=(t.get(0x20),t.get(0x1c,t.get(0x20) if 0x20 in t else None),t.get(0x18))
    res.setdefault(names[order[i]],None)
for n in ['white','black','red','green','blue','yellow','cyan','magenta','orange','pink','carbon','nitrogen','oxygen','hydrogen','sulfur']:
    print('%-10s'%n, res.get(n))
import json as J; open('color_pairs_raw.json','w').write(J.dumps({k:v for k,v in res.items()},indent=0))
