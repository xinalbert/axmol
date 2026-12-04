import struct,re,json
P='/Volumes/albert_xin/Applications/Open-Source-PyMOL.app/Contents/MacOS/lib/pymol/_cmd.cpython-311-darwin.so'
d=open(P,'rb').read()
# parse mach-o 64
magic,=struct.unpack_from('<I',d,0)
assert magic==0xfeedfacf, hex(magic)
ncmds,=struct.unpack_from('<I',d,16)
off=32
segs=[]
for _ in range(ncmds):
    cmd,csz=struct.unpack_from('<II',d,off)
    if cmd==0x19: # LC_SEGMENT_64
        name=d[off+8:off+24].split(b'\0')[0].decode()
        vm,vs,fo,fs=struct.unpack_from('<QQQQ',d,off+24)
        segs.append((name,vm,vs,fo,fs))
        print('seg',name,hex(vm),hex(vs),'fileoff',hex(fo))
        # sections
        nsec,=struct.unpack_from('<I',d,off+64)
        p=off+72
        for _s in range(nsec):
            sn=d[p:p+16].split(b'\0')[0].decode(); sg=d[p+16:p+32].split(b'\0')[0].decode()
            addr,size=struct.unpack_from('<QQ',d,p+32); foff,=struct.unpack_from('<I',d,p+48)
            print('   sec',sg+','+sn,hex(addr),'size',hex(size),'foff',hex(foff))
            p+=80
    off+=csz
def v2f(a):
    for name,vm,vs,fo,fs in segs:
        if vm<=a<vm+vs: return fo+(a-vm)
    return None
def f32at(a):
    f=v2f(a)
    return struct.unpack_from('<f',d,f)[0] if f is not None else None
print('---- pool around 0x3d5470 ----')
for a in range(0x3d5440,0x3d54a0,4):
    print(hex(a), f32at(a))
