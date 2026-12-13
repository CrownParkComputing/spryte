p='crates/front/src/gui/machine.rs'
s=open(p).read()
old='''            } else {
                self.boot_what_is_in_the_drawer();
            }'''
new='''            } else {
                // MUTATION: a disc in the drawer no longer boots.
            }'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
