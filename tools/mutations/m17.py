p='crates/front/src/gui/shelf.rs'
s=open(p).read()
old='''            .filter(|&index| self.show_hidden || !self.is_hidden(index))'''
new='''            .filter(|&index| { let _ = index; true })'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
