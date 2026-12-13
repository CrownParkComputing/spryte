p='crates/front/src/gui/machine.rs'
s=open(p).read()
old='''        self.machine.spin_speed +=
            (spin_goal - self.machine.spin_speed).clamp(-spin_step, spin_step);'''
new='''        self.machine.spin_speed = spin_goal;'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
