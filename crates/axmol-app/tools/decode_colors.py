import json,re,struct
b=json.load(open('evidence-bundle4.json'))
L=None
for r in b['records']:
    res=r.get('result')
    if r.get('operation')=='native_function_disassemble' and isinstance(res,dict) and res.get('entry')=='0x11be04':
        L=[l.strip() for l in res['assembly'].splitlines()]; break
f32=lambda v: struct.unpack('<f',struct.pack('<I',v&0xffffffff))[0]
reg={}; dreg={}; adrp={}; name=None; pend=None; rows=[]
def val(x):
    if x is None: return ''
    if isinstance(x,str): return x
    return round(f32(x),5)
for l in L:
    m=re.match(r'(0x[0-9a-f]+)\s+[0-9a-f]{8}\s+(.*)',l)
    if not m: continue
    addr,txt=m.group(1),m.group(2)
    g=re.search(r'adrp x(\d+), (0x[0-9a-f]+)',txt)
    if g: adrp[int(g.group(1))]=int(g.group(2),16); continue
    g=re.search(r'add x\d+, x(\d+), #0x[0-9a-f]+\s*;\s*"([a-z0-9_]+)"',txt)
    if g:
        if name: rows.append((name,addr,'','',''))
        name=g.group(2); continue
    g=re.search(r'mov w(\d+), #0x([0-9a-f]+)$',txt)
    if g: reg[int(g.group(1))]=int(g.group(2),16); continue
    g=re.search(r'mov w(\d+), #0x([0-9a-f]+), lsl #(\d+)',txt)
    if g: reg[int(g.group(1))]=(int(g.group(2),16)<<int(g.group(3)))&0xffffffff; continue
    g=re.search(r'movk w(\d+), #0x([0-9a-f]+), lsl #(\d+)',txt)
    if g: reg[int(g.group(1))]|=(int(g.group(2),16)<<int(g.group(3)))&0xffffffff; continue
    g=re.search(r'fmov v(\d+)\.2s, #([-\d.]+)',txt)
    if g: dreg[int(g.group(1))]=(float(g.group(2)),float(g.group(2))); continue
    g=re.search(r'movi v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',txt)
    if g: dreg[int(g.group(1))]=(f32(int(g.group(2),16)<<24),f32(int(g.group(2),16)<<24)); continue
    g=re.search(r'ldr d(\d+), \[x(\d+), #(0x[0-9a-f]+)\]',txt)
    if g: dreg[int(g.group(1))]=('POOL@0x%x'%(adrp.get(int(g.group(2)),0)+int(g.group(3),16)),'?'); continue
    g=re.search(r'stur d(\d+), \[x\d+, #-0x20\]',txt)
    if g and name: pend=dreg.get(int(g.group(1))); continue
    g=re.search(r'stur w(\d+), \[x\d+, #-0x18\]',txt)
    if g and name:
        a,bv=pend if isinstance(pend,tuple) else ('','')
        rows.append((name,addr,val(a) if not isinstance(a,str) else a, '' if isinstance(a,str) else val(bv), val(reg.get(int(g.group(1))))))
        name=None; pend=None
with open('named_colors.tsv','w') as fh:
    fh.write('name\tsite\tred\tgreen\tblue\n')
    for r_ in rows: fh.write('\t'.join(str(x) for x in r_)+'\n')
print('named blocks',len(rows))
for r_ in rows:
    if r_[0] in ('white','black','grey','carbon','nitrogen','oxygen','hydrogen','sulfur','blue','green','red','yellow','magenta','cyan','orange','purple','hotpink','slate','salmon','lime','teal','ruby','forest','deepblue','marine','olive','chlorine','bromine','iodine','iron','zinc','sodium','magnesium','calcium','potassium','fluorine','phosphorus','boron','helium','neon','argon','silicon','aluminum'):
        print('%-11s %-9s r=%-8s g=%-8s b=%s'%r_)
