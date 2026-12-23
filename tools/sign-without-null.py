#!/usr/bin/env python3
"""Signs again a CAdES envelope so that the digest algorithm inside the RSA
signature has no NULL parameters. OpenSSL cannot produce this form by itself.

Usage: sign-without-null.py <in.p7m> <private key> <out.p7m>
"""
import sys,hashlib,subprocess,os
def tlv(b,i):
    t=b[i]; l=b[i+1]; j=i+2
    if l&0x80:
        n=l&0x7f
        if n==0: return t,None,j,None
        l=int.from_bytes(b[j:j+n],'big'); j+=n
    return t,l,j,j+l
def kids(b,s,e):
    out=[]; i=s
    while i<e:
        t,l,j,k=tlv(b,i); out.append((t,i,j,k)); i=k
    return out
src,key,dst=sys.argv[1:4]
b=bytearray(open(src,'rb').read())
t,l,j,e=tlv(b,0); c=kids(b,j,e); t,i,j,e=c[1]; t,l,j,e=tlv(b,j)
sd=kids(b,j,e); si=kids(b,sd[-1][2],sd[-1][3])[0]; sk=kids(b,si[2],si[3])
attrs=[x for x in sk if x[0]==0xa0][0]; sig=[x for x in sk if x[0]==0x04][-1]
a=bytes(b[attrs[1]:attrs[3]]); h=hashlib.sha256(b'\x31'+a[1:]).digest()
di=bytes.fromhex('302f300b0609608648016503040201'+'0420')+h
assert len(di)==49
s=subprocess.run(['openssl','pkeyutl','-sign','-inkey',key,'-pkeyopt','rsa_padding_mode:pkcs1'],input=di,capture_output=True,check=True).stdout
assert len(s)==sig[3]-sig[2],(len(s),sig[3]-sig[2])
b[sig[2]:sig[3]]=s
open(dst,'wb').write(b)
