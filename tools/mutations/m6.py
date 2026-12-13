p='crates/front/src/image.rs'
s=open(p).read()
old='''    if magic_ok {'''
new='''    if false {'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
