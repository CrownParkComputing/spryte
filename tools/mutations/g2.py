# The shelf is offered whether or not the drawer is open.
p='crates/front/src/gui/shelf.rs'
s=open(p).read()
old='        if self.games.is_empty() || !self.machine.tray_open || self.machine.load.is_some() {'
new='        if self.games.is_empty() || self.machine.load.is_some() {'
assert old in s
open(p,'w').write(s.replace(old,new,1))
