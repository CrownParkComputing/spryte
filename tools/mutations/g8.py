# The platter stops dead on eject instead of coasting down.
p='crates/front/src/gui/machine.rs'
s=open(p).read()
old='''        let spin_step = dt * 1.2;
        self.machine.spin_speed +=
            (spin_goal - self.machine.spin_speed).clamp(-spin_step, spin_step);'''
new='''        self.machine.spin_speed = spin_goal; // MUTATION: stops dead'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
