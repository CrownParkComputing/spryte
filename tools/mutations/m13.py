p='crates/front/src/gui/machine.rs'
s=open(p).read()
old='''            self.machine.intro_goal = 0.0;'''
new='''            self.machine.intro_goal = 1.0;'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
