# Powering off leaves the machine standing on the table instead of boxed.
p='crates/front/src/gui/machine.rs'
s=open(p).read()
old='''            self.machine.case_open = None;
            self.machine.intro_goal = 0.0;'''
new='''            self.machine.case_open = None;
            // MUTATION: it never goes back in its box.'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
