# Shutting the drawer on nothing boots nothing: the machine sits there.
p='crates/front/src/gui/machine.rs'
s=open(p).read()
old='''                self.machine.anim.disc_drop = 0.0;
                self.boot_what_is_in_the_drawer();'''
new='''                self.machine.anim.disc_drop = 0.0;
                // MUTATION: an empty drawer starts nothing.'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
