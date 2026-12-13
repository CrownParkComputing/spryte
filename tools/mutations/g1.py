# POWER unpacks the machine but leaves the drawer shut.
p='crates/front/src/gui/machine.rs'
s=open(p).read()
old='''            self.machine.intro_goal = 1.0;
            self.machine.tray_open = true;
            self.state.status = "drawer open — put a disc in, or shut it for the BIOS".to_string();
            return;'''
new='''            self.machine.intro_goal = 1.0;
            // MUTATION: unpacked, but the drawer stays shut.
            self.state.status = "drawer open — put a disc in, or shut it for the BIOS".to_string();
            return;'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
