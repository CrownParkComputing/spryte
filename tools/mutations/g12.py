# An open drawer no longer keeps the disc on show, so an ejected disc vanishes.
p='crates/front/src/gui/machine.rs'
s=open(p).read()
old='                self.state.disc.is_some() || self.machine.tray_open || self.state.running'
new='                self.state.disc.is_some() || self.state.running // MUTATION: disc vanishes on eject'
assert old in s
open(p,'w').write(s.replace(old,new,1))
