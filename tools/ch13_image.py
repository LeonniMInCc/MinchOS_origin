"""Read-only course filesystem inspector, explicit little endian, bounded reads."""
import struct
from pathlib import Path
BLOCK=512
MAX=(27+128)*BLOCK
class Image:
    def __init__(self,path):
        self.data=Path(path).read_bytes()
        magic,total,ib,ia,db,da=struct.unpack_from('<6I',self.data)
        assert magic==0x43434e55 and total*512<=len(self.data)
        assert 1+ib+ia+db+da==total
        self.inode_start=1+ib;self.inode_count=ia*4;self.data_start=1+ib+ia+db;self.total=total
    def block(self,n):
        assert self.data_start<=n<self.total
        return self.data[n*BLOCK:(n+1)*BLOCK]
    def inode(self,n):
        assert 0<=n<self.inode_count
        return struct.unpack_from('<32I',self.data,self.inode_start*512+n*128)
    def read(self,n):
        i=self.inode(n);size=i[0];assert size<=MAX
        blocks=list(i[1:28])
        if size>27*512:blocks+=list(struct.unpack('<128I',self.block(i[28])))
        return b''.join(self.block(b)for b in blocks[:(size+511)//512])[:size]
    def files(self):
        root=self.read(0);assert len(root)%32==0
        out={}
        for p in range(0,len(root),32):
            name=root[p:p+28].split(b'\0',1)[0].decode();n=struct.unpack_from('<I',root,p+28)[0]
            assert name and name not in out
            out[name]=self.read(n)
        return out
