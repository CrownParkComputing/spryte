p='crates/front/src/gui/machine.rs'
s=open(p).read()
old='''    fn intro_done(&mut self) {
        // The machine arrives shut and empty, as one does. POWER is what
        // opens the drawer; nothing is put in for the player.
    }'''
new='''    fn intro_done(&mut self) {
        // MUTATION: back to opening the drawer by itself.
        if self.state.disc.is_none() && self.machine.load.is_none() {
            self.machine.tray_open = true;
        }
    }'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
