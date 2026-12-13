p='crates/front/src/gui/shelf.rs'
s=open(p).read()
old='''        ((self.machine.settled - SHELF_WAIT) / SHELF_FADE).clamp(0.0, 1.0)'''
new='''        1.0'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
