import struct, json, re
P='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
D=open(P,'rb').read()
def f32(u): return struct.unpack('<f',struct.pack('<I',u&0xffffffff))[0]
def fr(a): return f32(struct.unpack_from('<I',D,a)[0])
b=json.load(open('evidence-bundle4.json'))
raw=None
for r in b['records']:
    res=r.get('result')
    if r.get('operation')=='native_function_disassemble' and isinstance(res,dict) and res.get('entry')=='0x11be04':
        raw=res['assembly'].splitlines(); break
# parse "0xADDR  BBBB  mnemonic ops"
ins=[]
for l in raw:
    m=re.match(r'\s*(0x[0-9a-f]+)\s+([0-9a-f]{8})\s+(.*)',l)
    if m: ins.append((int(m.group(1),16), int(m.group(2),16), m.group(3)))
print('instructions',len(ins))
fmov_imm = {0x3e4ccccd:0.2,0x3f800000:1.0,0x3f000000:0.5,0x3f333333:0.7,0x3e99999a:0.3,0x3f400000:0.75,0x3e666666:0.225,0x3f800000:1.0,0x00000000:0.0,0x3f666666:0.9,0x3f200000:0.625,0x3f266666:0.65,0x3f4ccccd:0.8,0x3f333333:0.7,0x3f19999a:0.6,0x3f133333:0.575,0x3f0ccccd:0.55,0x3f066666:0.525}
W={}; Db={}
name=None; rows=[]; adrp={}
for a,enc,txt in ins:
    t=txt.split(';')[0]
    g=re.match(r'adrp x(\d+), (0x[0-9a-f]+)',t)
    if g: adrp[int(g.group(1))]=int(g.group(2),16); continue
    g=re.search(r'add x\d+, x(\d+), #0x[0-9a-f]+\s*;\s*"([a-z0-9_]+)"',txt)
    if g: name=g.group(2); rows.append([name,a,None,None,None,'']); continue
    g=re.match(r'mov w(\d+), #0x([0-9a-f]+)$',t)
    if g: W[int(g.group(1))]=int(g.group(2),16); continue
    g=re.match(r'mov w(\d+), #0x([0-9a-f]+), lsl #(\d+)',t)
    if g: W[int(g.group(1))]=(int(g.group(2),16)<<int(g.group(3)))&0xffffffff; continue
    g=re.match(r'movk w(\d+), #0x([0-9a-f]+), lsl #(\d+)',t)
    if g: W[int(g.group(1))]|=(int(g.group(2),16)<<int(g.group(3)))&0xffffffff; continue
    g=re.match(r'fmov v(\d+)\.2s, #([-\d.]+)',t)
    if g: Db[int(g.group(1))]=(float(g.group(2)),float(g.group(2))); continue
    g=re.match(r'movi v(\d+)\.2s, #0x([0-9a-f]+), lsl #24',t)
    if g: v=f32(int(g.group(2),16)<<24); Db[int(g.group(1))]=(v,v); continue
    g=re.match(r'ldr d(\d+), \[x(\d+), #(0x[0-9a-f]+)\]',t)
    if g:
        addr=adrp.get(int(g.group(2)),0)+int(g.group(3),16)
        Db[int(g.group(1))]=(fr(addr),fr(addr+4),hex(addr)); continue
    g=re.match(r'stur d(\d+), \[x\d+, #-0x20\]',t)
    if g and name:
        d=Db.get(int(g.group(1)))
        if d: rows[len(rows)-1][2],rows[len(rows)-1][3]=d[0],d[1]
        continue
    g=re.match(r'stur w(\d+), \[x\d+, #-0x18\]',t)
    if g and name:
        u=W.get(int(g.group(1)))
        rows[len(rows)-1][4]=round(f32(u),5) if u is not None else ''
with open('named_colors.tsv','w') as fh:
    fh.write('name\tsite\tred\tgreen\tblue\n')
    for n,a,r,g2,bl,pool in rows: fh.write('%s\t0x%x\t%s\t%s\t%s\n'%(n,a,r if r is not None else '',g2,bl))
print('colors',len(rows))
for n,a,r,g2,bl,_ in rows:
    print('%-14s 0x%06x  r=%-6s g=%-6s b=%s'%(n,a,r,g2,bl))
